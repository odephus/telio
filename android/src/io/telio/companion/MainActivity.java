package io.telio.companion;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class MainActivity extends Activity {
    private static final int CONNECT_PERMISSION = 1;
    private static final int NOTIFICATION_PERMISSION = 2;
    private static final int PICK_TRANSFER_FILE = 3;
    private static final int BACKGROUND = Color.rgb(12, 17, 27);
    private static final int SURFACE = Color.rgb(22, 31, 47);
    private static final int TEXT = Color.rgb(237, 243, 252);
    private static final int MUTED = Color.rgb(161, 177, 200);
    private static final int MINT = Color.rgb(128, 234, 198);

    private TextView status;
    private Button pick;
    private Button share;
    private Button found;
    private Switch allowVolume;
    private final Runnable refresh = this::refresh;
    private AndroidUpdate updates;
    private TextView updateStatus;
    private Button updateButton;
    private boolean updateVisible;
    private boolean waitForInstallPermission;
    private final Runnable refreshUpdate = this::refreshUpdate;

    @Override protected void attachBaseContext(Context base) {
        super.attachBaseContext(Language.localized(base));
    }

    @Override public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        updates = AndroidUpdate.get(this);
        waitForInstallPermission = savedInstanceState != null && savedInstanceState.getBoolean("installPermission");
        getWindow().setStatusBarColor(BACKGROUND);
        getWindow().setNavigationBarColor(BACKGROUND);

        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setBackgroundColor(BACKGROUND);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(24), dp(24), dp(24), dp(24));
        scroll.addView(content);
        setContentView(scroll);
        if (Build.VERSION.SDK_INT >= 30) {
            scroll.setOnApplyWindowInsetsListener((view, insets) -> {
                android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom);
                return WindowInsets.CONSUMED;
            });
        }

        TextView logo = label("ϟ", 30, MINT, true);
        logo.setGravity(Gravity.CENTER);
        logo.setBackground(shape(SURFACE, 14));
        content.addView(logo, new LinearLayout.LayoutParams(dp(52), dp(52)));
        add(content, label("Telio", 36, TEXT, true), 16);
        add(content, label(getString(R.string.description), 16, MUTED, false), 4);
        Button language = button(getString(R.string.language), BACKGROUND, MINT);
        language.setOnClickListener(view -> chooseLanguage());
        add(content, language, 8);

        status = label("", 16, MINT, true);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        status.setBackground(shape(SURFACE, 14));
        status.setPadding(dp(16), dp(15), dp(16), dp(15));
        add(content, status, 25);

        add(content, label(getString(R.string.windows_pc), 15, TEXT, true), 24);
        pick = button(getString(R.string.choose_pc), SURFACE, TEXT);
        pick.setOnClickListener(view -> chooseComputer());
        add(content, pick, 8);
        Button settings = button(getString(R.string.open_bluetooth_settings), BACKGROUND, MINT);
        settings.setOnClickListener(view -> startActivity(new Intent(Settings.ACTION_BLUETOOTH_SETTINGS)));
        add(content, settings, 3);

        share = button(getString(R.string.start_sharing), MINT, BACKGROUND);
        share.setOnClickListener(view -> {
            if (TelemetryService.state.running) stopService(service());
            else startSharing();
        });
        add(content, share, 18);
        Switch allowFinder = new Switch(this);
        allowFinder.setText(R.string.allow_find);
        allowFinder.setTextColor(TEXT);
        android.content.SharedPreferences preferences = getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE);
        allowFinder.setChecked(preferences.getBoolean(FindTone.ALLOWED, false));
        allowFinder.setOnCheckedChangeListener((button, enabled) -> {
            preferences.edit().putBoolean(FindTone.ALLOWED, enabled).apply();
            if (!enabled) TelemetryService.stopFinder();
        });
        add(content, allowFinder, 20);
        found = button(getString(R.string.found_it), MINT, BACKGROUND);
        found.setOnClickListener(view -> TelemetryService.stopFinder());
        found.setVisibility(TelemetryService.isFinding() ? View.VISIBLE : View.GONE);
        add(content, found, 4);
        allowVolume = new Switch(this);
        allowVolume.setText(R.string.allow_volume);
        allowVolume.setTextColor(TEXT);
        allowVolume.setChecked(preferences.getBoolean(VolumeControl.ALLOWED, false));
        allowVolume.setOnCheckedChangeListener((button, enabled) ->
            preferences.edit().putBoolean(VolumeControl.ALLOWED, enabled).apply());
        add(content, allowVolume, 14);
        Button files = button(getString(R.string.file_transfer), SURFACE, MINT);
        files.setOnClickListener(view -> chooseFileTransfer());
        add(content, files, 12);
        add(content, label(getString(R.string.updates), 15, TEXT, true), 22);
        updateStatus = label("", 14, MUTED, false);
        updateStatus.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        add(content, updateStatus, 6);
        updateButton = button(getString(R.string.update), SURFACE, MINT);
        updateButton.setOnClickListener(view -> requestUpdate());
        add(content, updateButton, 5);
        refreshUpdate();
        add(content, label(getString(R.string.setup_hint), 14, MUTED, false), 14);
    }

    @Override protected void onStart() {
        super.onStart();
        TelemetryService.onStateChanged = refresh;
        updates.listen(refreshUpdate);
        refresh();
    }

    @Override protected void onResume() {
        super.onResume();
        updateVisible = true;
        refresh();
        refreshUpdate();
        if (waitForInstallPermission) {
            waitForInstallPermission = false;
            if (canInstallPackages()) updates.install();
        }
        openRequestedUpdate();
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (updateVisible) openRequestedUpdate();
    }

    private void openRequestedUpdate() {
        if (updates.takeNotificationRequest()) requestUpdate();
    }

    @Override protected void onPause() {
        updateVisible = false;
        super.onPause();
    }

    @Override protected void onStop() {
        if (TelemetryService.onStateChanged == refresh) TelemetryService.onStateChanged = null;
        updates.stopListening(refreshUpdate);
        super.onStop();
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        state.putBoolean("installPermission", waitForInstallPermission);
        super.onSaveInstanceState(state);
    }

    private boolean canInstallPackages() {
        return Build.VERSION.SDK_INT < 26 || getPackageManager().canRequestPackageInstalls();
    }

    private void requestUpdate() {
        if (!canInstallPackages()) {
            waitForInstallPermission = true;
            try {
                startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName())));
            } catch (ActivityNotFoundException | SecurityException noSettings) {
                waitForInstallPermission = false;
                updateStatus.setText(R.string.update_permission);
            }
        } else {
            updates.install();
        }
    }

    private void refreshUpdate() {
        updateStatus.setText(updates.description(this));
        updateButton.setVisibility(updates.hasUpdate() ? View.VISIBLE : View.GONE);
        updateButton.setEnabled(updates.canInstall());
        if (updateVisible) {
            Intent confirmation = updates.takeConfirmation();
            if (confirmation != null) {
                try { startActivity(confirmation); }
                catch (ActivityNotFoundException | SecurityException unavailable) {
                    updateStatus.setText(R.string.update_screen_failed);
                }
            }
        }
    }

    private void chooseLanguage() {
        String selected = Language.selected(this);
        String[] tags = {"", "tr", "en"};
        String[] choices = {getString(R.string.language_system), "Türkçe", "English"};
        int current = "tr".equals(selected) ? 1 : "en".equals(selected) ? 2 : 0;
        new AlertDialog.Builder(this).setTitle(R.string.language)
            .setSingleChoiceItems(choices, current, (dialog, choice) -> {
                dialog.dismiss();
                if (!selected.equals(tags[choice])) {
                    Language.select(this, tags[choice]);
                    TelemetryService.refreshSharing();
                    updates.refreshNoticeLanguage();
                    recreate();
                }
            }).setNegativeButton(android.R.string.cancel, null).show();
    }

    private void chooseFileTransfer() {
        new AlertDialog.Builder(this).setTitle(R.string.file_transfer)
            .setMessage(R.string.file_transfer_help)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(R.string.choose_transfer_file, (dialog, which) -> {
                try {
                    startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*")
                        .addCategory(Intent.CATEGORY_OPENABLE), PICK_TRANSFER_FILE);
                } catch (ActivityNotFoundException failure) {
                    showMessage(R.string.file_transfer, R.string.file_transfer_unavailable, false);
                }
            }).show();
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK_TRANSFER_FILE || result != RESULT_OK || data == null) return;
        Uri file = data.getData();
        if (file == null || !"content".equals(file.getScheme())) return;
        try {
            String type = getContentResolver().getType(file);
            Intent share = new Intent(Intent.ACTION_SEND).setType(type == null ? "application/octet-stream" : type)
                .putExtra(Intent.EXTRA_STREAM, file).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            share.setClipData(ClipData.newRawUri("", file));
            startActivity(Intent.createChooser(share, getString(R.string.choose_bluetooth_share)));
        } catch (ActivityNotFoundException | SecurityException failure) {
            showMessage(R.string.file_transfer, R.string.file_transfer_unavailable, false);
        }
    }

    private void chooseComputer() {
        if (!connectAllowed()) {
            requestPermissions(new String[] {Manifest.permission.BLUETOOTH_CONNECT}, CONNECT_PERMISSION);
            return;
        }
        BluetoothAdapter bluetooth = TelemetryService.adapter(this);
        if (bluetooth == null || !bluetooth.isEnabled()) {
            showMessage(R.string.enable_bluetooth, R.string.open_settings_to_pair, true);
            return;
        }
        List<BluetoothDevice> devices = new ArrayList<>(bluetooth.getBondedDevices());
        Collections.sort(devices, (left, right) -> String.CASE_INSENSITIVE_ORDER.compare(deviceName(left), deviceName(right)));
        if (devices.isEmpty()) {
            showMessage(R.string.no_paired_devices, R.string.pair_from_windows, true);
            return;
        }
        String[] labels = new String[devices.size()];
        int selected = -1;
        for (int i = 0; i < labels.length; i++) {
            BluetoothDevice device = devices.get(i);
            labels[i] = deviceName(device) + "  ·  " + device.getAddress();
            if (device.getAddress().equals(selectedAddress())) selected = i;
        }
        new AlertDialog.Builder(this).setTitle(R.string.choose_windows_pc)
            .setSingleChoiceItems(labels, selected, (dialog, index) -> {
                String address = devices.get(index).getAddress();
                if (!address.equals(selectedAddress())) {
                    getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE).edit()
                        .putString(TelemetryService.COMPUTER, address).remove(VolumeControl.ALLOWED).apply();
                    allowVolume.setChecked(false);
                }
                dialog.dismiss();
                refresh();
            }).setNegativeButton(android.R.string.cancel, null).show();
    }

    private void startSharing() {
        if (selectedDevice() == null) {
            chooseComputer();
            return;
        }
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            && !getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE).getBoolean("notificationRequested", false)) {
            getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE).edit().putBoolean("notificationRequested", true).apply();
            requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, NOTIFICATION_PERMISSION);
            return;
        }
        launchSharing();
    }

    private void launchSharing() {
        try {
            if (Build.VERSION.SDK_INT >= 26) startForegroundService(service());
            else startService(service());
        } catch (SecurityException | IllegalStateException failure) {
            showMessage(R.string.sharing_failed, R.string.checking_pairing, false);
        }
    }

    @Override public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request == CONNECT_PERMISSION) {
            if (connectAllowed()) {
                chooseComputer();
            } else {
                new AlertDialog.Builder(this).setTitle(R.string.bluetooth_permission)
                    .setMessage(R.string.nearby_permission)
                    .setNegativeButton(android.R.string.cancel, null).setPositiveButton(R.string.app_settings, (dialog, which) ->
                        startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", getPackageName(), null))))
                    .show();
            }
        } else if (request == NOTIFICATION_PERMISSION && selectedDevice() != null) {
            launchSharing();
        }
    }

    private void refresh() {
        boolean running = TelemetryService.state.running;
        boolean finding = TelemetryService.isFinding();
        status.setText(finding ? R.string.tap_found_it : TelemetryService.state.message);
        status.setTextColor(running ? MINT : MUTED);
        found.setVisibility(finding ? View.VISIBLE : View.GONE);
        BluetoothDevice selected = selectedDevice();
        pick.setText(selected == null ? getString(R.string.choose_pc) : deviceName(selected) + "  ▾");
        pick.setEnabled(!running);
        allowVolume.setEnabled(selected != null);
        share.setText(running ? R.string.stop_sharing : R.string.start_sharing);
    }

    private BluetoothDevice selectedDevice() {
        if (!connectAllowed()) return null;
        BluetoothAdapter bluetooth = TelemetryService.adapter(this);
        if (bluetooth == null || !bluetooth.isEnabled()) return null;
        String selected = selectedAddress();
        for (BluetoothDevice device : bluetooth.getBondedDevices()) {
            if (device.getAddress().equals(selected)) return device;
        }
        return null;
    }

    private boolean connectAllowed() {
        return Build.VERSION.SDK_INT < 31 || checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED;
    }

    private String selectedAddress() {
        return getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE).getString(TelemetryService.COMPUTER, "");
    }

    private String deviceName(BluetoothDevice device) {
        String name = device.getName();
        return name == null || name.trim().isEmpty() ? getString(R.string.bluetooth_device) : name;
    }

    private Intent service() { return new Intent(this, TelemetryService.class); }

    private void showMessage(int title, int message, boolean settings) {
        AlertDialog.Builder dialog = new AlertDialog.Builder(this).setTitle(title).setMessage(message);
        if (settings) {
            dialog.setNegativeButton(android.R.string.cancel, null).setPositiveButton(R.string.bluetooth_settings,
                (value, which) -> startActivity(new Intent(Settings.ACTION_BLUETOOTH_SETTINGS)));
        } else {
            dialog.setPositiveButton(android.R.string.ok, null);
        }
        dialog.show();
    }

    private Button button(String text, int color, int foreground) {
        Button button = new Button(this);
        button.setText(text);
        button.setAllCaps(false);
        button.setTextSize(15);
        button.setTextColor(foreground);
        button.setMinHeight(dp(50));
        android.content.res.ColorStateList ripple = android.content.res.ColorStateList.valueOf(0x3189b8b0);
        button.setBackground(new android.graphics.drawable.RippleDrawable(ripple, shape(color, 12), null));
        return button;
    }

    private TextView label(String text, int size, int color, boolean bold) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(size);
        view.setTextColor(color);
        if (bold) view.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        return view;
    }

    private GradientDrawable shape(int color, int radius) {
        GradientDrawable background = new GradientDrawable();
        background.setColor(color);
        background.setCornerRadius(dp(radius));
        return background;
    }

    private void add(LinearLayout layout, View view, int spaceAbove) {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(-1, -2);
        params.topMargin = dp(spaceAbove);
        layout.addView(view, params);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }
}
