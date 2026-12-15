package io.telio.companion;

import android.app.NotificationManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.PowerManager;
import java.nio.charset.StandardCharsets;

final class Telemetry {
    private final Context context;
    private final AudioManager audio;
    private final NotificationManager notifications;
    private final PowerManager power;
    private final BatteryManager batteryManager;
    private final IntentFilter batteryFilter = new IntentFilter(Intent.ACTION_BATTERY_CHANGED);

    Telemetry(Context context) {
        this.context = context;
        audio = context.getSystemService(AudioManager.class);
        notifications = context.getSystemService(NotificationManager.class);
        power = context.getSystemService(PowerManager.class);
        batteryManager = context.getSystemService(BatteryManager.class);
    }

    byte[] read() {
        Intent battery = context.registerReceiver(null, batteryFilter);
        int level = -1;
        int state = -1;
        int temperature = Integer.MIN_VALUE;
        int source = -1;
        if (battery != null) {
            level = percent(battery.getIntExtra(BatteryManager.EXTRA_LEVEL, -1),
                            battery.getIntExtra(BatteryManager.EXTRA_SCALE, -1));
            int status = battery.getIntExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_UNKNOWN);
            // Android reports battery temperature in tenths of a degree Celsius.
            temperature = battery.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Integer.MIN_VALUE);
            source = battery.getIntExtra(BatteryManager.EXTRA_PLUGGED, -1);
            if (status == BatteryManager.BATTERY_STATUS_CHARGING) {
                state = 1;
            } else if (status == BatteryManager.BATTERY_STATUS_FULL) {
                state = 2;
            } else if (source >= 0) {
                state = source == 0 ? 0 : 3;
            }
        }
        int ringer = audio == null ? -1 : audio.getRingerMode();
        if (ringer < AudioManager.RINGER_MODE_SILENT || ringer > AudioManager.RINGER_MODE_NORMAL) {
            ringer = -1;
        }
        return encode(level, state, temperature, source, power != null && power.isPowerSaveMode(), ringer, dnd(),
                      volume(AudioManager.STREAM_MUSIC), volume(AudioManager.STREAM_RING),
                      volume(AudioManager.STREAM_NOTIFICATION), volume(AudioManager.STREAM_ALARM));
    }

    String chargeEstimate() {
        if (Build.VERSION.SDK_INT >= 28 && batteryManager != null) {
            long millis = batteryManager.computeChargeTimeRemaining();
            if (millis > 0 && millis <= 86_400_000) return "TELIO/E|" + (millis + 59_999) / 60_000 + "\n";
        }
        return "";
    }

    private int dnd() {
        if (notifications == null) return -1;
        try {
            switch (notifications.getCurrentInterruptionFilter()) {
                case NotificationManager.INTERRUPTION_FILTER_ALL: return 0;
                case NotificationManager.INTERRUPTION_FILTER_PRIORITY:
                case NotificationManager.INTERRUPTION_FILTER_NONE:
                case NotificationManager.INTERRUPTION_FILTER_ALARMS: return 1;
                default: return -1;
            }
        } catch (SecurityException ignored) {
            return -1;
        }
    }

    private int volume(int stream) {
        if (audio == null) return -1;
        try {
            return audio.isStreamMute(stream) ? 0 : percent(audio.getStreamVolume(stream), audio.getStreamMaxVolume(stream));
        } catch (IllegalArgumentException | SecurityException ignored) {
            return -1;
        }
    }

    private static int percent(int value, int maximum) {
        if (value < 0 || maximum <= 0) return -1;
        return Math.min(100, Math.round(100.0f * value / maximum));
    }

    static byte[] encode(int battery, int power, int temperature, int source, boolean saver, int ringer, int dnd,
                         int media, int ring, int notifications, int alarm) {
        String measuredTemperature = temperature >= -500 && temperature <= 1250 ? Integer.toString(temperature) : "?";
        // Older widgets ignore the optional line and continue reading the original frame.
        String line = "TELIO/P|" + measuredTemperature + "|" + source + "\n"
            + "TELIO/1|" + battery + "|" + power + "|" + (saver ? 1 : 0)
            + "|" + ringer + "|" + dnd + "|" + media + "|" + ring + "|" + notifications + "|" + alarm + "\n";
        return line.getBytes(StandardCharsets.US_ASCII);
    }
}
