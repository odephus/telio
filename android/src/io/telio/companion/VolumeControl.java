package io.telio.companion;

import android.content.Context;
import android.content.SharedPreferences;
import android.media.AudioManager;
import android.os.Build;
import java.util.concurrent.atomic.AtomicBoolean;

final class VolumeControl {
    static final String ALLOWED = "allow-volume";
    private static final String COMMAND = "TELIO/VOLUME|";
    private static final int[] STREAMS = { AudioManager.STREAM_MUSIC, AudioManager.STREAM_RING,
        AudioManager.STREAM_NOTIFICATION, AudioManager.STREAM_ALARM };

    private final AudioManager audio;
    private final SharedPreferences preferences;
    private final AtomicBoolean rejected = new AtomicBoolean();

    VolumeControl(Context context) {
        audio = context.getSystemService(AudioManager.class);
        preferences = context.getSharedPreferences(TelemetryService.PREFERENCES, Context.MODE_PRIVATE);
    }

    private boolean allowed() {
        return audio != null && !audio.isVolumeFixed() && preferences.getBoolean(ALLOWED, false);
    }

    String wireStatus() {
        return "TELIO/V|" + (allowed() ? 1 : 0) + "|" + (rejected.getAndSet(false) ? 1 : 0) + "\n";
    }

    void handle(String line) {
        if (!line.startsWith(COMMAND)) return;
        String[] values = line.substring(COMMAND.length()).split("\\|", -1);
        if (values.length != 2 || !values[0].matches("[0-3]") || !values[1].matches("[0-9]{1,3}")) return;
        int percent = Integer.parseInt(values[1]);
        if (percent > 100) return;
        if (allowed()) {
            int stream = STREAMS[Integer.parseInt(values[0])];
            try {
                int maximum = audio.getStreamMaxVolume(stream);
                int minimum = Build.VERSION.SDK_INT >= 28 ? audio.getStreamMinVolume(stream) : 0;
                audio.setStreamVolume(stream, Math.max(minimum, Math.round(maximum * percent / 100f)), 0);
                return;
            } catch (IllegalArgumentException | SecurityException ignored) {
                // Android may refuse changes that would cross its Do Not Disturb policy.
            }
        }
        rejected.set(true);
    }
}
