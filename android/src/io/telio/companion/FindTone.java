package io.telio.companion;

import android.app.NotificationManager;
import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioTrack;
import android.os.Handler;
import android.os.Looper;

final class FindTone {
    static final String ALLOWED = "allowFindTone";
    private final Context context;
    private final Runnable onChanged;
    private final Handler timer = new Handler(Looper.getMainLooper());
    private final Runnable stopLater = this::stop;
    private AudioTrack track;

    FindTone(Context context, Runnable onChanged) {
        this.context = context;
        this.onChanged = onChanged;
    }

    synchronized boolean isPlaying() { return track != null; }

    synchronized int status() {
        if (!context.getSharedPreferences(TelemetryService.PREFERENCES, Context.MODE_PRIVATE).getBoolean(ALLOWED, false)) return 0;
        if (track != null) return 2;
        AudioManager audio = context.getSystemService(AudioManager.class);
        NotificationManager notifications = context.getSystemService(NotificationManager.class);
        try {
            if (audio == null || audio.getRingerMode() != AudioManager.RINGER_MODE_NORMAL
                || audio.getStreamVolume(AudioManager.STREAM_NOTIFICATION) == 0
                || (notifications != null && notifications.getCurrentInterruptionFilter() != NotificationManager.INTERRUPTION_FILTER_ALL)) return 3;
        } catch (SecurityException unavailable) {
            return 3;
        }
        return 1;
    }

    synchronized void play() {
        if (status() != 1) return;
        final int rate = 16000;
        short[] samples = new short[rate];
        for (int i = 0; i < 10400; i++) {
            int part = i % 5200;
            if (part >= 4000) continue;
            double envelope = Math.min(1.0, Math.min(part, 3999 - part) / 240.0);
            samples[i] = (short)(14000 * envelope * Math.sin(2 * Math.PI * (i < 5200 ? 880 : 1175) * i / rate));
        }
        try {
            track = new AudioTrack.Builder()
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_EVENT).build())
                .setAudioFormat(new AudioFormat.Builder().setSampleRate(rate).setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                .setTransferMode(AudioTrack.MODE_STATIC).setBufferSizeInBytes(rate * 2).build();
            AudioManager audio = context.getSystemService(AudioManager.class);
            for (AudioDeviceInfo device : audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                if (device.getType() == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER) {
                    track.setPreferredDevice(device);
                    break;
                }
            }
            if (track.write(samples, 0, samples.length) != samples.length || track.setLoopPoints(0, samples.length, 9) != AudioTrack.SUCCESS) {
                stop();
                return;
            }
            track.play();
            timer.postDelayed(stopLater, 10_000);
            onChanged.run();
        } catch (IllegalStateException | IllegalArgumentException | UnsupportedOperationException unavailable) {
            stop();
        }
    }

    synchronized void stop() {
        timer.removeCallbacks(stopLater);
        if (track != null) {
            track.release();
            track = null;
            onChanged.run();
        }
    }
}
