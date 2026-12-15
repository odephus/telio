package io.telio.companion;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

public final class UpdateInstallReceiver extends BroadcastReceiver {
    @Override public void onReceive(Context context, Intent intent) {
        AndroidUpdate.get(context).onInstallResult(intent);
    }
}
