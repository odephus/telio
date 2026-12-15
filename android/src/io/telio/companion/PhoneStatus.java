package io.telio.companion;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.os.Build;
import android.os.PowerManager;

final class PhoneStatus {
    private final AudioManager audio;
    private final ConnectivityManager networks;
    private final PowerManager power;
    private final AudioAttributes media = new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build();

    PhoneStatus(Context context) {
        audio = context.getSystemService(AudioManager.class);
        networks = context.getSystemService(ConnectivityManager.class);
        power = context.getSystemService(PowerManager.class);
    }

    String read(int finder) {
        int screen = power == null ? -1 : power.isInteractive() ? 1 : 0;
        boolean headphones = false;
        int route = 0;
        if (audio != null) {
            for (AudioDeviceInfo device : audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                if (kind(device) == 2) headphones = true;
            }
            if (Build.VERSION.SDK_INT >= 33) {
                for (AudioDeviceInfo device : audio.getAudioDevicesForAttributes(media)) {
                    int kind = kind(device);
                    route = route == 0 || route == kind ? kind : 4;
                }
            }
        }
        return "TELIO/I|" + screen + "|" + network() + "|" + route + "|" + (headphones ? 1 : 0) + "|" + finder + "\n";
    }

    private int network() {
        if (networks == null) return 0;
        Network active = networks.getActiveNetwork();
        if (active == null) return 1;
        NetworkCapabilities capabilities = networks.getNetworkCapabilities(active);
        if (capabilities == null) return 0;
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return 2;
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) return 3;
        if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) return 4;
        return 5;
    }

    private static int kind(AudioDeviceInfo device) {
        switch (device.getType()) {
            case AudioDeviceInfo.TYPE_BUILTIN_SPEAKER:
            case AudioDeviceInfo.TYPE_BUILTIN_EARPIECE: return 1;
            case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP:
            case AudioDeviceInfo.TYPE_BLUETOOTH_SCO:
            case AudioDeviceInfo.TYPE_BLE_HEADSET:
            case AudioDeviceInfo.TYPE_BLE_SPEAKER:
            case AudioDeviceInfo.TYPE_HEARING_AID: return 2;
            case AudioDeviceInfo.TYPE_WIRED_HEADSET:
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES:
            case AudioDeviceInfo.TYPE_USB_HEADSET: return 3;
            default: return 4;
        }
    }
}
