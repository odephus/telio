package io.telio.companion;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothServerSocket;
import android.bluetooth.BluetoothSocket;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import java.io.BufferedInputStream;
import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.UUID;

public final class TelemetryService extends Service {
    static final String PREFERENCES = "telio";
    static final String COMPUTER = "computer";
    private static final UUID SERVICE = UUID.fromString("a1d02418-4fbd-4298-a205-2a9cba567b4a");
    private static final String STOP = "io.telio.companion.STOP";
    private static final String FOUND = "io.telio.companion.FOUND";
    private static final String CHANNEL = "telio-bluetooth";
    private static final int NOTIFICATION = 1;
    private static final State IDLE = new State(false, R.string.sharing_off);

    // The service and activity share a process. State and the visible listener live on its main thread.
    static State state = IDLE;
    static Runnable onStateChanged;
    private static TelemetryService active;

    private final Handler main = new Handler(Looper.getMainLooper());
    private Session session;
    private final FindTone finder = new FindTone(this, () -> main.post(this::refreshNotification));

    static void stopFinder() { if (active != null) active.finder.stop(); }
    static boolean isFinding() { return active != null && active.finder.isPlaying(); }
    static void refreshSharing() { if (active != null) active.refreshNotification(); }

    static final class State {
        final boolean running;
        final int message;

        State(boolean running, int message) {
            this.running = running;
            this.message = message;
        }
    }

    static BluetoothAdapter adapter(Context context) {
        BluetoothManager manager = context.getSystemService(BluetoothManager.class);
        return manager == null ? null : manager.getAdapter();
    }

    private static void publish(State next) {
        state = next;
        if (onStateChanged != null) onStateChanged.run();
    }

    @Override public IBinder onBind(Intent intent) { return null; }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null || STOP.equals(intent.getAction())) {
            stopSelf();
            return START_NOT_STICKY;
        }
        if (FOUND.equals(intent.getAction())) {
            finder.stop();
            if (session == null) stopSelf(startId);
            return START_NOT_STICKY;
        }
        if (session != null) return START_NOT_STICKY;

        String approved = getSharedPreferences(PREFERENCES, MODE_PRIVATE).getString(COMPUTER, "");
        BluetoothAdapter bluetooth = adapter(this);
        try {
            if (bluetooth == null || !bluetooth.isEnabled() || !BluetoothAdapter.checkBluetoothAddress(approved)
                || !bluetooth.getBondedDevices().contains(bluetooth.getRemoteDevice(approved))) {
                fail(R.string.turn_on_and_select);
                return START_NOT_STICKY;
            }
            startForeground(NOTIFICATION, notification());
            active = this;
            session = new Session(bluetooth, approved);
            publish(new State(true, R.string.bluetooth_starting));
            session.worker.start();
        } catch (SecurityException | IllegalStateException failure) {
            fail(R.string.sharing_permission_failed);
        }
        return START_NOT_STICKY;
    }

    private void fail(int message) {
        publish(new State(false, message));
        stopSelf();
    }

    @SuppressWarnings("deprecation")
    private Notification notification() {
        Context strings = Language.localized(this);
        boolean finding = finder.isPlaying();
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            NotificationManager manager = getSystemService(NotificationManager.class);
            manager.createNotificationChannel(new NotificationChannel(CHANNEL, strings.getString(R.string.sharing_channel), NotificationManager.IMPORTANCE_LOW));
            builder = new Notification.Builder(this, CHANNEL);
        } else {
            builder = new Notification.Builder(this).setPriority(Notification.PRIORITY_LOW);
        }
        int pendingFlags = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
        PendingIntent open = PendingIntent.getActivity(this, 1, new Intent(this, MainActivity.class), pendingFlags);
        PendingIntent stop = PendingIntent.getService(this, 2, new Intent(this, TelemetryService.class).setAction(STOP), pendingFlags);
        builder.setSmallIcon(R.drawable.ic_status)
            .setContentTitle(strings.getString(finding ? R.string.finding_phone : R.string.sharing_on))
            .setContentText(strings.getString(finding ? R.string.tap_found_it : R.string.sharing_details))
            .setContentIntent(open).setOnlyAlertOnce(true).setOngoing(true);
        if (finding) {
            PendingIntent found = PendingIntent.getService(this, 5, new Intent(this, TelemetryService.class).setAction(FOUND), pendingFlags);
            builder.addAction(new Notification.Action.Builder(null, strings.getString(R.string.found_it), found).build());
        }
        return builder.addAction(new Notification.Action.Builder(null, strings.getString(R.string.stop_sharing), stop).build()).build();
    }

    private void refreshNotification() {
        if (active != this || session == null) return;
        NotificationManager manager = getSystemService(NotificationManager.class);
        if (manager != null) manager.notify(NOTIFICATION, notification());
        if (onStateChanged != null) onStateChanged.run();
    }

    @Override public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        refreshNotification();
        AndroidUpdate.get(this).refreshNoticeLanguage();
    }

    @Override public void onDestroy() {
        if (active == this) active = null;
        finder.stop();
        if (session != null) {
            session.close();
            session = null;
        }
        if (state.running) publish(IDLE);
        super.onDestroy();
    }

    private final class Session {
        final Thread worker;
        final BluetoothAdapter bluetooth;
        final String approved;
        private volatile boolean stopping;
        private BluetoothServerSocket server;
        private BluetoothSocket client;

        Session(BluetoothAdapter bluetooth, String approved) {
            this.bluetooth = bluetooth;
            this.approved = approved;
            worker = new Thread(this::serve, "telio-rfcomm");
        }

        void serve() {
            Telemetry telemetry = new Telemetry(TelemetryService.this);
            try (BluetoothServerSocket listener = bluetooth.listenUsingRfcommWithServiceRecord("Telio", SERVICE)) {
                synchronized (this) {
                    if (stopping) return;
                    server = listener;
                }
                while (!stopping) {
                    status(R.string.waiting_for_pc);
                    // The secure RFCOMM channel authenticates the bond. Only the user-selected bond receives data.
                    BluetoothSocket socket = listener.accept();
                    try {
                        synchronized (this) {
                            if (stopping) return;
                            client = socket;
                        }
                        if (approved.equalsIgnoreCase(socket.getRemoteDevice().getAddress())) {
                            share(socket, telemetry);
                        }
                    } finally {
                        closeQuietly(socket);
                        synchronized (this) { client = null; }
                    }
                }
            } catch (IOException | SecurityException failure) {
                main.post(() -> {
                    if (session == this && !stopping) fail(R.string.sharing_disconnected);
                });
            }
        }

        private void share(BluetoothSocket socket, Telemetry telemetry) {
            PowerManager manager = getSystemService(PowerManager.class);
            PowerManager.WakeLock wake = manager.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Telio:activeLink");
            wake.acquire();
            Thread commands = null;
            try (Accessories accessories = new Accessories(TelemetryService.this, bluetooth, approved)) {
                OutputStream output = socket.getOutputStream();
                AndroidUpdate updates = AndroidUpdate.get(TelemetryService.this);
                PhoneStatus phone = new PhoneStatus(TelemetryService.this);
                VolumeControl volume = new VolumeControl(TelemetryService.this);
                commands = new Thread(() -> commands(socket, updates, volume), "telio-bluetooth-input");
                commands.start();
                status(R.string.sharing_connected);
                while (!stopping) {
                    // Older widgets clear pending status fields when they see an unfamiliar line.
                    output.write(volume.wireStatus().getBytes(StandardCharsets.US_ASCII));
                    String estimate = telemetry.chargeEstimate();
                    if (!estimate.isEmpty()) output.write(estimate.getBytes(StandardCharsets.US_ASCII));
                    output.write(phone.read(finder.status()).getBytes(StandardCharsets.US_ASCII));
                    output.write(accessories.read().getBytes(StandardCharsets.UTF_8));
                    output.write(updates.wireStatus().getBytes(StandardCharsets.US_ASCII));
                    output.write(telemetry.read());
                    output.flush();
                    Thread.sleep(3000);
                }
            } catch (IOException disconnected) {
                // Return to accept so a Windows widget can reconnect.
            } catch (InterruptedException stopped) {
                Thread.currentThread().interrupt();
            } finally {
                closeQuietly(socket);
                if (commands != null) {
                    try { commands.join(2000); }
                    catch (InterruptedException stopped) { Thread.currentThread().interrupt(); }
                }
                finder.stop();
                wake.release();
            }
        }

        private void commands(BluetoothSocket socket, AndroidUpdate updates, VolumeControl volume) {
            try (InputStream input = new BufferedInputStream(socket.getInputStream(), 4096)) {
                StringBuilder line = new StringBuilder(128);
                int next;
                // This reader belongs to the same authenticated RFCOMM socket as the status writer.
                while (!stopping && (next = input.read()) != -1) {
                    if (next == '\n') {
                        if ("TELIO/FIND".contentEquals(line)) finder.play();
                        else if ("TELIO/SILENCE".contentEquals(line)) finder.stop();
                        else if (line.indexOf("TELIO/APK|") == 0) updates.receive(ApkWire.parse(line.toString()), input);
                        else if (line.indexOf("TELIO/VOLUME|") == 0) volume.handle(line.toString());
                        line.setLength(0);
                    } else if (line.length() < 128 && next >= 32 && next <= 126) {
                        line.append((char)next);
                    } else {
                        throw new IOException("Invalid Telio command");
                    }
                }
            } catch (IOException disconnected) {
                // Closing the socket also wakes the status writer.
            } finally {
                closeQuietly(socket);
            }
        }

        private void status(int message) {
            main.post(() -> {
                if (session == this && !stopping) publish(new State(true, message));
            });
        }

        void close() {
            BluetoothServerSocket openServer;
            BluetoothSocket openClient;
            synchronized (this) {
                stopping = true;
                openServer = server;
                openClient = client;
            }
            worker.interrupt();
            closeQuietly(openServer);
            closeQuietly(openClient);
        }
    }

    private static void closeQuietly(Closeable socket) {
        if (socket == null) return;
        try { socket.close(); } catch (IOException ignored) { }
    }
}
