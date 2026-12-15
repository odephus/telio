package io.telio.companion;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Arrays;
import java.util.HashSet;

final class AndroidUpdate {
    private static final String PREFS = "android-update";
    private static final String CHANNEL = "telio-android-update";
    private static final String INSTALL_RESULT = "io.telio.companion.UPDATE_RESULT";
    private static final int NOTICE = 2;
    private static AndroidUpdate instance;

    private final Context context;
    private final SharedPreferences preferences;
    private final File directory;
    private final PackageInfo installed;
    private final Handler main = new Handler(Looper.getMainLooper());
    private Ready ready;
    private String receiving;
    private String rejected;
    private int message;
    private boolean installing;
    private boolean notificationRequest;
    private Intent confirmation;
    private Runnable onChanged;

    static synchronized AndroidUpdate get(Context context) {
        if (instance == null) instance = new AndroidUpdate(context.getApplicationContext());
        return instance;
    }

    private AndroidUpdate(Context context) {
        this.context = context;
        preferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        directory = new File(context.getFilesDir(), "updates");
        try { installed = context.getPackageManager().getPackageInfo(context.getPackageName(), signingFlag()); }
        catch (PackageManager.NameNotFoundException missing) { throw new IllegalStateException(missing); }
        String version = preferences.getString("version", "");
        String hash = preferences.getString("hash", "");
        long code = preferences.getLong("code", 0);
        if (ApkWire.validVersion(version) && ApkWire.validHash(hash)) {
            File file = apk(hash);
            if (code > code(installed) && file.isFile() && file.length() > 0 && file.length() <= ApkWire.MAX_BYTES) {
                ready = new Ready(version, hash, file);
            }
        }
        // Keep the last verified candidate across restarts and discard interrupted transfers.
        File[] files = directory.listFiles();
        if (files != null) {
            for (File file : files) if (ready == null || !ready.file.equals(file)) file.delete();
        }
        if (ready == null) {
            preferences.edit().remove("version").remove("hash").remove("code").apply();
            NotificationManager notifications = context.getSystemService(NotificationManager.class);
            if (notifications != null) notifications.cancel(NOTICE);
        }
    }

    synchronized String wireStatus() {
        if (!ApkWire.validVersion(installed.versionName)) return "";
        String prefix = "TELIO/U|" + installed.versionName + "|";
        if (receiving != null) return prefix + receiving + "|1\n";
        if (rejected != null) return prefix + rejected + "|3\n";
        if (ready != null) return prefix + ready.version + "|2\n";
        return prefix + "-|0\n";
    }

    void receive(ApkWire packet, InputStream input) throws IOException {
        boolean accept;
        synchronized (this) {
            accept = receiving == null && !installing && !packet.version.equals(installed.versionName)
                && (ready == null || !ready.hash.equals(packet.hash));
            if (accept) {
                receiving = packet.version;
                rejected = null;
                message = 0;
            }
        }
        if (!accept) {
            packet.copy(input, null);
            return;
        }
        File temporary = null;
        try {
            changed();
            if (!directory.isDirectory() && !directory.mkdirs()) throw new IOException("No APK cache directory");
            temporary = File.createTempFile("incoming-", ".apk", directory);
            boolean verified;
            try (OutputStream output = new FileOutputStream(temporary)) { verified = packet.copy(input, output); }
            PackageInfo candidate = verified ? verifiedPackage(temporary, packet.version) : null;
            if (candidate == null || !stage(packet, candidate, temporary)) {
                synchronized (this) {
                    rejected = packet.version;
                    message = R.string.update_received_invalid;
                }
            } else {
                notifyUpdate(null);
            }
        } finally {
            if (temporary != null) temporary.delete();
            synchronized (this) { receiving = null; }
            changed();
        }
    }

    private synchronized boolean stage(ApkWire packet, PackageInfo candidate, File temporary) {
        long candidateCode = code(candidate);
        if (installing || (ready != null && candidateCode <= preferences.getLong("code", 0))) return false;
        File file = apk(packet.hash);
        if (!temporary.renameTo(file)) return false;
        if (!preferences.edit().putString("version", packet.version).putString("hash", packet.hash).putLong("code", candidateCode).commit()) {
            file.delete();
            return false;
        }
        if (ready != null && !ready.file.equals(file)) ready.file.delete();
        ready = new Ready(packet.version, packet.hash, file);
        message = 0;
        return true;
    }

    private PackageInfo verifiedPackage(File file, String version) {
        try {
            PackageInfo candidate = context.getPackageManager().getPackageArchiveInfo(file.getPath(), signingFlag());
            if (candidate == null || !context.getPackageName().equals(candidate.packageName)
                    || !version.equals(candidate.versionName) || code(candidate) <= code(installed)) return null;
            Signature[] expected = signers(installed);
            Signature[] actual = signers(candidate);
            if (expected == null || actual == null || expected.length == 0
                    || !new HashSet<>(Arrays.asList(expected)).equals(new HashSet<>(Arrays.asList(actual)))) return null;
            return candidate;
        } catch (RuntimeException invalidPackage) { return null; }
    }

    @SuppressWarnings("deprecation")
    private static int signingFlag() {
        return Build.VERSION.SDK_INT >= 28 ? PackageManager.GET_SIGNING_CERTIFICATES : PackageManager.GET_SIGNATURES;
    }

    @SuppressWarnings("deprecation")
    private static Signature[] signers(PackageInfo info) {
        return Build.VERSION.SDK_INT >= 28 ? info.signingInfo == null ? null : info.signingInfo.getApkContentsSigners() : info.signatures;
    }

    @SuppressWarnings("deprecation")
    private static long code(PackageInfo info) { return Build.VERSION.SDK_INT >= 28 ? info.getLongVersionCode() : info.versionCode; }

    private File apk(String hash) { return new File(directory, hash + ".apk"); }

    synchronized void listen(Runnable observer) { onChanged = observer; }

    synchronized void stopListening(Runnable observer) {
        if (onChanged == observer) onChanged = null;
    }

    private void changed() {
        main.post(() -> {
            Runnable observer;
            synchronized (this) { observer = onChanged; }
            if (observer != null) observer.run();
        });
    }

    synchronized boolean hasUpdate() { return ready != null; }
    synchronized boolean canInstall() { return ready != null && receiving == null && !installing; }

    synchronized void requestFromNotification() { notificationRequest = canInstall(); }

    synchronized boolean takeNotificationRequest() {
        boolean requested = notificationRequest;
        notificationRequest = false;
        return requested;
    }

    synchronized String description(Context strings) {
        if (installing) return strings.getString(R.string.update_installing);
        if (receiving != null) return strings.getString(R.string.update_receiving, receiving);
        if (message != 0) return strings.getString(message);
        if (ready != null) return strings.getString(R.string.update_ready, ready.version);
        return strings.getString(R.string.update_hint);
    }

    synchronized Intent takeConfirmation() {
        Intent pending = confirmation;
        confirmation = null;
        return pending;
    }

    void install() {
        Ready candidate;
        synchronized (this) {
            if (!canInstall()) return;
            installing = true;
            confirmation = null;
            candidate = ready;
            message = 0;
        }
        changed();
        new Thread(() -> commit(candidate), "telio-apk-install").start();
    }

    private void commit(Ready candidate) {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        int id = -1;
        try {
            try (InputStream file = new FileInputStream(candidate.file)) {
                if (!ApkWire.digest(file).equals(candidate.hash) || verifiedPackage(candidate.file, candidate.version) == null) {
                    throw new IOException("Invalid staged Telio APK");
                }
            }
            int previous = preferences.getInt("session", -1);
            if (previous != -1 && installer.getSessionInfo(previous) != null) installer.abandonSession(previous);
            PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            params.setAppPackageName(context.getPackageName());
            params.setSize(candidate.file.length());
            if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
            id = installer.createSession(params);
            if (!preferences.edit().putInt("session", id).commit()) throw new IOException("Install session could not be saved");
            try (PackageInstaller.Session session = installer.openSession(id)) {
                try (OutputStream dest = session.openWrite("base.apk", 0, candidate.file.length());
                     InputStream source = new FileInputStream(candidate.file)) {
                    byte[] buffer = new byte[4096];
                    int count;
                    while ((count = source.read(buffer)) > 0) dest.write(buffer, 0, count);
                    session.fsync(dest);
                }
                Intent recipient = new Intent(context, UpdateInstallReceiver.class).setAction(INSTALL_RESULT);
                int flags = PendingIntent.FLAG_UPDATE_CURRENT;
                if (Build.VERSION.SDK_INT >= 31) flags |= PendingIntent.FLAG_MUTABLE;
                PendingIntent callback = PendingIntent.getBroadcast(context, id, recipient, flags);
                session.commit(callback.getIntentSender());
            }
        } catch (IOException | RuntimeException failure) {
            if (id != -1) {
                try { installer.abandonSession(id); } catch (RuntimeException ignored) { }
            }
            finish(false);
        }
    }

    void onInstallResult(Intent intent) {
        if (!INSTALL_RESULT.equals(intent.getAction()) || intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
                != preferences.getInt("session", -2)) return;
        int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            @SuppressWarnings("deprecation")
            Intent approval = intent.getParcelableExtra(Intent.EXTRA_INTENT);
            if (approval == null) { finish(false); return; }
            approval.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            synchronized (this) { installing = true; confirmation = approval; }
            notifyUpdate(approval);
            changed();
        } else {
            finish(status == PackageInstaller.STATUS_SUCCESS);
        }
    }

    private void finish(boolean success) {
        preferences.edit().remove("session").apply();
        synchronized (this) {
            installing = false;
            confirmation = null;
            if (success && ready != null) {
                ready.file.delete();
                ready = null;
                preferences.edit().remove("version").remove("hash").remove("code").apply();
            }
            message = success ? R.string.update_success : R.string.update_install_failed;
        }
        NotificationManager notifications = context.getSystemService(NotificationManager.class);
        if (notifications != null) notifications.cancel(NOTICE);
        if (!success) notifyUpdate(null);
        changed();
    }

    @SuppressWarnings("deprecation")
    private synchronized void notifyUpdate(Intent approval) {
        if (ready == null) return;
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        if (manager == null) return;
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) return;
        Context strings = Language.localized(context);
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(new NotificationChannel(CHANNEL, strings.getString(R.string.updates), NotificationManager.IMPORTANCE_DEFAULT));
            builder = new Notification.Builder(context, CHANNEL);
        } else {
            builder = new Notification.Builder(context);
        }
        Intent action = approval == null ? new Intent(context, UpdateEntryActivity.class) : approval;
        PendingIntent open = PendingIntent.getActivity(context, approval == null ? 3 : 4, action,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        String body = approval == null ? strings.getString(R.string.update_ready, ready.version) : strings.getString(R.string.update_approve);
        manager.notify(NOTICE, builder.setSmallIcon(R.drawable.ic_status).setContentTitle(strings.getString(R.string.update_title))
            .setContentText(body).setContentIntent(open).setOnlyAlertOnce(true).setAutoCancel(true)
            .addAction(new Notification.Action.Builder(null, strings.getString(R.string.update), open).build()).build());
    }

    synchronized void refreshNoticeLanguage() {
        if (ready == null || (installing && confirmation == null)) return;
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        if (manager == null) return;
        for (android.service.notification.StatusBarNotification notice : manager.getActiveNotifications()) {
            if (notice.getId() == NOTICE) {
                notifyUpdate(confirmation);
                return;
            }
        }
    }

    private static final class Ready {
        final String version;
        final String hash;
        final File file;

        Ready(String version, String hash, File file) {
            this.version = version;
            this.hash = hash;
            this.file = file;
        }
    }
}
