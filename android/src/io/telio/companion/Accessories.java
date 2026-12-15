package io.telio.companion;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

final class Accessories implements AutoCloseable, BluetoothProfile.ServiceListener {
    private static final String BATTERY_CHANGED = "android.bluetooth.device.action.BATTERY_LEVEL_CHANGED";
    private static final String BATTERY_EXTRA = "android.bluetooth.device.extra.BATTERY_LEVEL";
    private static final UUID BATTERY_SERVICE = UUID.fromString("0000180f-0000-1000-8000-00805f9b34fb");
    private static final UUID BATTERY_LEVEL = UUID.fromString("00002a19-0000-1000-8000-00805f9b34fb");
    private final BluetoothManager manager;
    private final Context context;
    private final BluetoothAdapter adapter;
    private final String computer;
    private final Handler timer = new Handler(Looper.getMainLooper());
    private final Map<Integer, BluetoothProfile> profiles = new HashMap<>();
    private final Map<String, Integer> levels = new HashMap<>();
    private final Map<String, Long> tried = new HashMap<>();
    private BluetoothGatt probe;
    private boolean registered;
    private boolean closed;
    private long nextProbe;

    private final BroadcastReceiver battery = new BroadcastReceiver() {
        @Override public void onReceive(Context ignored, Intent intent) {
            BluetoothDevice device = intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE);
            int level = intent.getIntExtra(BATTERY_EXTRA, -1);
            if (device != null && level >= 0 && level <= 100) {
                synchronized (Accessories.this) {
                    try {
                        if (!closed && !computer.equalsIgnoreCase(device.getAddress()) && adapter.getBondedDevices().contains(device)) {
                            levels.put(device.getAddress(), level);
                        }
                    } catch (SecurityException revoked) { }
                }
            }
        }
    };

    Accessories(Context context, BluetoothAdapter adapter, String computer) {
        this.context = context;
        this.adapter = adapter;
        this.computer = computer.toUpperCase(Locale.ROOT);
        manager = context.getSystemService(BluetoothManager.class);
        adapter.getProfileProxy(context, this, BluetoothProfile.A2DP);
        adapter.getProfileProxy(context, this, BluetoothProfile.HEADSET);
        if (Build.VERSION.SDK_INT >= 33) adapter.getProfileProxy(context, this, BluetoothProfile.LE_AUDIO);
        try {
            IntentFilter filter = new IntentFilter(BATTERY_CHANGED);
            if (Build.VERSION.SDK_INT >= 33) context.registerReceiver(battery, filter, "android.permission.BLUETOOTH_PRIVILEGED", null, Context.RECEIVER_EXPORTED);
            else context.registerReceiver(battery, filter, "android.permission.BLUETOOTH_PRIVILEGED", null);
            registered = true;
        } catch (SecurityException ignored) { }
    }

    @Override public synchronized void onServiceConnected(int profile, BluetoothProfile service) {
        if (closed) adapter.closeProfileProxy(profile, service);
        else profiles.put(profile, service);
    }

    @Override public synchronized void onServiceDisconnected(int profile) { profiles.remove(profile); }

    synchronized String read() {
        Map<String, BluetoothDevice> active = new LinkedHashMap<>();
        for (BluetoothProfile profile : profiles.values()) {
            for (BluetoothDevice device : profile.getConnectedDevices()) active.put(device.getAddress(), device);
        }
        if (manager != null) {
            for (BluetoothDevice device : manager.getConnectedDevices(BluetoothProfile.GATT)) active.put(device.getAddress(), device);
        }
        active.remove(computer);
        tried.keySet().retainAll(active.keySet());
        StringBuilder lines = new StringBuilder();
        long now = SystemClock.elapsedRealtime();
        int count = 0;
        for (BluetoothDevice device : active.values()) {
            if (count++ == 4) break;
            String name = device.getName();
            if (name == null || name.trim().isEmpty()) name = Language.localized(context).getString(R.string.bluetooth_accessory);
            name = name.replace('|', ' ').replaceAll("[\\p{Cntrl}\\p{Cf}]", "");
            int end = name.offsetByCodePoints(0, Math.min(20, name.codePointCount(0, name.length())));
            String address = device.getAddress();
            int level = levels.containsKey(address) ? levels.get(address) : -1;
            lines.append("TELIO/A|").append(level).append('|').append(name, 0, end).append('\n');
            if (probe == null && now >= nextProbe && device.getType() != BluetoothDevice.DEVICE_TYPE_CLASSIC
                && device.getBondState() == BluetoothDevice.BOND_BONDED
                && (!tried.containsKey(address) || now - tried.get(address) >= 120_000)) {
                tried.put(address, now);
                nextProbe = now + 12_000;
                startProbe(device);
            }
        }
        return lines.toString();
    }

    private void startProbe(BluetoothDevice device) {
        probe = device.connectGatt(context, false, new BluetoothGattCallback() {
            @Override public void onConnectionStateChange(BluetoothGatt gatt, int status, int state) {
                synchronized (Accessories.this) {
                    if (probe != gatt) return;
                    if (status != BluetoothGatt.GATT_SUCCESS || state != BluetoothProfile.STATE_CONNECTED || !gatt.discoverServices()) finish(gatt);
                }
            }
            @Override public void onServicesDiscovered(BluetoothGatt gatt, int status) {
                synchronized (Accessories.this) {
                    if (probe != gatt) return;
                    BluetoothGattService service = gatt.getService(BATTERY_SERVICE);
                    BluetoothGattCharacteristic value = service == null ? null : service.getCharacteristic(BATTERY_LEVEL);
                    if (status != BluetoothGatt.GATT_SUCCESS || value == null || !gatt.readCharacteristic(value)) finish(gatt);
                }
            }
            @Override public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
                store(gatt, characteristic.getValue(), status);
            }
            @Override public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, byte[] value, int status) {
                store(gatt, value, status);
            }
        }, BluetoothDevice.TRANSPORT_LE);
        BluetoothGatt gatt = probe;
        if (gatt != null) timer.postDelayed(() -> finish(gatt), 8000);
    }

    private synchronized void store(BluetoothGatt gatt, byte[] value, int status) {
        if (probe != gatt) return;
        if (status == BluetoothGatt.GATT_SUCCESS && value != null && value.length > 0 && (value[0] & 255) <= 100) {
            levels.put(gatt.getDevice().getAddress(), value[0] & 255);
        }
        finish(gatt);
    }

    private synchronized void finish(BluetoothGatt gatt) {
        if (probe == gatt && gatt != null) {
            probe = null;
            gatt.close();
        }
    }

    @Override public synchronized void close() {
        closed = true;
        timer.removeCallbacksAndMessages(null);
        if (registered) context.unregisterReceiver(battery);
        for (Map.Entry<Integer, BluetoothProfile> entry : profiles.entrySet()) adapter.closeProfileProxy(entry.getKey(), entry.getValue());
        profiles.clear();
        finish(probe);
    }
}
