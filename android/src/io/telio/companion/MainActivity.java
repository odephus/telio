package io.telio.companion;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.content.ActivityNotFoundException;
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
    private static final int BACKGROUND = Color.rgb(12, 17, 27);
    private static final int SURFACE = Color.rgb(22, 31, 47);
    private static final int TEXT = Color.rgb(237, 243, 252);
    private static final int MUTED = Color.rgb(161, 177, 200);
    private static final int MINT = Color.rgb(128, 234, 198);

    private TextView status;
    private Button pick;
    private Button share;
    private final Runnable refresh = this::refresh;
    private AndroidUpdate updates;
    private TextView updateStatus;
    private Button updateButton;
    private boolean updateVisible;
    private boolean waitForInstallPermission;
    private final Runnable refreshUpdate = this::refreshUpdate;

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
        add(content, label("Telefon durumunu Bluetooth ile bilgisayarında gör.", 16, MUTED, false), 4);

        status = label("", 16, MINT, true);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        status.setBackground(shape(SURFACE, 14));
        status.setPadding(dp(16), dp(15), dp(16), dp(15));
        add(content, status, 25);

        add(content, label("Windows bilgisayarı", 15, TEXT, true), 24);
        pick = button("Bilgisayar seç", SURFACE, TEXT);
        pick.setOnClickListener(view -> chooseComputer());
        add(content, pick, 8);
        Button settings = button("Bluetooth ayarlarını aç", BACKGROUND, MINT);
        settings.setOnClickListener(view -> startActivity(new Intent(Settings.ACTION_BLUETOOTH_SETTINGS)));
        add(content, settings, 3);

        share = button("Paylaşımı başlat", MINT, BACKGROUND);
        share.setOnClickListener(view -> {
            if (TelemetryService.state.running) stopService(service());
            else startSharing();
        });
        add(content, share, 18);
        Switch allowFinder = new Switch(this);
        allowFinder.setText("Bu bilgisayar telefonu çaldırabilsin");
        allowFinder.setTextColor(TEXT);
        android.content.SharedPreferences preferences = getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE);
        allowFinder.setChecked(preferences.getBoolean(FindTone.ALLOWED, false));
        allowFinder.setOnCheckedChangeListener((button, enabled) -> {
            preferences.edit().putBoolean(FindTone.ALLOWED, enabled).apply();
            if (!enabled) TelemetryService.stopFinder();
        });
        add(content, allowFinder, 20);
        Button silence = button("Bulma sesini durdur", SURFACE, MINT);
        silence.setOnClickListener(view -> TelemetryService.stopFinder());
        add(content, silence, 4);
        add(content, label("Telio güncellemeleri", 15, TEXT, true), 22);
        updateStatus = label("", 14, MUTED, false);
        updateStatus.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        add(content, updateStatus, 6);
        updateButton = button("Güncelle", SURFACE, MINT);
        updateButton.setOnClickListener(view -> requestUpdate());
        add(content, updateButton, 5);
        refreshUpdate();
        add(content, label("Önce Windows ile telefonu eşleştir. Paylaşımı başlattıktan sonra Windows'taki Telio'dan telefonunu seç.", 14, MUTED, false), 14);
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
                updateStatus.setText("Android ayarlarından Telio için uygulama kurma izni ver.");
            }
        } else {
            updates.install();
        }
    }

    private void refreshUpdate() {
        updateStatus.setText(updates.description());
        updateButton.setVisibility(updates.hasUpdate() ? View.VISIBLE : View.GONE);
        updateButton.setEnabled(updates.canInstall());
        if (updateVisible) {
            Intent confirmation = updates.takeConfirmation();
            if (confirmation != null) {
                try { startActivity(confirmation); }
                catch (ActivityNotFoundException | SecurityException unavailable) {
                    updateStatus.setText("Android kurulum ekranı açılamadı. Telio bildiriminden tekrar dene.");
                }
            }
        }
    }

    private void chooseComputer() {
        if (!connectAllowed()) {
            requestPermissions(new String[] {Manifest.permission.BLUETOOTH_CONNECT}, CONNECT_PERMISSION);
            return;
        }
        BluetoothAdapter bluetooth = TelemetryService.adapter(this);
        if (bluetooth == null || !bluetooth.isEnabled()) {
            showMessage("Bluetooth'u aç", "Windows ile eşleştirmek için Bluetooth ayarlarını aç.", true);
            return;
        }
        List<BluetoothDevice> devices = new ArrayList<>(bluetooth.getBondedDevices());
        Collections.sort(devices, (left, right) -> String.CASE_INSENSITIVE_ORDER.compare(deviceName(left), deviceName(right)));
        if (devices.isEmpty()) {
            showMessage("Eşleştirilmiş cihaz yok", "Telefonu Windows'un Bluetooth ayarlarından eşleştir.", true);
            return;
        }
        String[] labels = new String[devices.size()];
        int selected = -1;
        for (int i = 0; i < labels.length; i++) {
            BluetoothDevice device = devices.get(i);
            labels[i] = deviceName(device) + "  ·  " + device.getAddress();
            if (device.getAddress().equals(selectedAddress())) selected = i;
        }
        new AlertDialog.Builder(this).setTitle("Windows bilgisayarını seç")
            .setSingleChoiceItems(labels, selected, (dialog, index) -> {
                getSharedPreferences(TelemetryService.PREFERENCES, MODE_PRIVATE).edit()
                    .putString(TelemetryService.COMPUTER, devices.get(index).getAddress()).apply();
                dialog.dismiss();
                refresh();
            }).setNegativeButton("Vazgeç", null).show();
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
            showMessage("Paylaşım başlatılamadı", "Telio açıkken Bluetooth iznini ve eşleştirmeyi kontrol et.", false);
        }
    }

    @Override public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request == CONNECT_PERMISSION) {
            if (connectAllowed()) {
                chooseComputer();
            } else {
                new AlertDialog.Builder(this).setTitle("Bluetooth izni gerekiyor")
                    .setMessage("Bilgisayar seçmek için Telio'ya Yakındaki Cihazlar iznini ver.")
                    .setNegativeButton("Vazgeç", null).setPositiveButton("Uygulama ayarları", (dialog, which) ->
                        startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", getPackageName(), null))))
                    .show();
            }
        } else if (request == NOTIFICATION_PERMISSION && selectedDevice() != null) {
            launchSharing();
        }
    }

    private void refresh() {
        boolean running = TelemetryService.state.running;
        status.setText(TelemetryService.state.message);
        status.setTextColor(running ? MINT : MUTED);
        BluetoothDevice selected = selectedDevice();
        pick.setText(selected == null ? "Bilgisayar seç" : deviceName(selected) + "  ▾");
        pick.setEnabled(!running);
        share.setText(running ? "Paylaşımı durdur" : "Paylaşımı başlat");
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
        return name == null || name.trim().isEmpty() ? "Bluetooth cihazı" : name;
    }

    private Intent service() { return new Intent(this, TelemetryService.class); }

    private void showMessage(String title, String message, boolean settings) {
        AlertDialog.Builder dialog = new AlertDialog.Builder(this).setTitle(title).setMessage(message);
        if (settings) {
            dialog.setNegativeButton("Vazgeç", null).setPositiveButton("Bluetooth ayarları",
                (value, which) -> startActivity(new Intent(Settings.ACTION_BLUETOOTH_SETTINGS)));
        } else {
            dialog.setPositiveButton("Tamam", null);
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
