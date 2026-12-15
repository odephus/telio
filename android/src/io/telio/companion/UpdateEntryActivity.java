package io.telio.companion;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/** Entry point for the immutable, user-tapped update notification. */
public final class UpdateEntryActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        AndroidUpdate.get(this).requestFromNotification();
        startActivity(new Intent(this, MainActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP));
        finish();
    }
}
