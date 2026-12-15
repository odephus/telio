package io.telio.companion;

import android.content.Context;
import android.content.res.Configuration;
import java.util.Locale;

final class Language {
    private static final String KEY = "language";

    private Language() { }

    static String selected(Context context) {
        return context.getSharedPreferences(TelemetryService.PREFERENCES, Context.MODE_PRIVATE)
            .getString(KEY, "");
    }

    static void select(Context context, String tag) {
        context.getSharedPreferences(TelemetryService.PREFERENCES, Context.MODE_PRIVATE)
            .edit().putString(KEY, tag).apply();
    }

    static Context localized(Context base) {
        String tag = selected(base);
        if (!"tr".equals(tag) && !"en".equals(tag)) return base;
        Configuration configuration = new Configuration(base.getResources().getConfiguration());
        configuration.setLocale(Locale.forLanguageTag(tag));
        return base.createConfigurationContext(configuration);
    }
}
