package io.github.giligili;

import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;

public final class HostDevice {
    private HostDevice() {}

    public static boolean isTelevision(Context context) {
        if ("tv".equals(BuildConfig.BUILD_TYPE)) return true;
        if ("release".equals(BuildConfig.BUILD_TYPE)) return false;
        int mode = context.getResources().getConfiguration().uiMode & Configuration.UI_MODE_TYPE_MASK;
        return mode == Configuration.UI_MODE_TYPE_TELEVISION
                || context.getPackageManager().hasSystemFeature(PackageManager.FEATURE_LEANBACK);
    }
}
