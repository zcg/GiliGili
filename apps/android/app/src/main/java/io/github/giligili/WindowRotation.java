package io.github.giligili;

import android.app.Activity;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Bundle;

/** A temporary request for the fullscreen Activity only. Never change the system rotation lock. */
public final class WindowRotation {
    interface Host {
        boolean rotatableDisplay();
        Configuration configuration();
        boolean inMultiWindow();
        boolean inPip();
        int requestedOrientation();
        void setRequestedOrientation(int orientation);
    }

    private static final String PREVIOUS = "orientationBeforeFullscreen";
    private static final String LOCKED = "orientationLocked";
    private final Host host;
    private Integer previous;
    private boolean locked;

    public WindowRotation(Activity activity, Bundle state) {
        this(activityHost(activity), state);
    }

    WindowRotation(Host host, Bundle state) {
        this.host = host;
        if (state != null) {
            if (state.containsKey(PREVIOUS)) previous = state.getInt(PREVIOUS);
            locked = state.getBoolean(LOCKED, false);
        }
    }

    private static Host activityHost(Activity activity) {
        PackageManager pm = activity.getPackageManager();
        boolean rotatableDisplay = !pm.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
                && pm.hasSystemFeature(PackageManager.FEATURE_SCREEN_PORTRAIT)
                && pm.hasSystemFeature(PackageManager.FEATURE_SCREEN_LANDSCAPE);
        return new Host() {
            @Override public boolean rotatableDisplay() { return rotatableDisplay; }
            @Override public Configuration configuration() { return activity.getResources().getConfiguration(); }
            @Override public boolean inMultiWindow() { return activity.isInMultiWindowMode(); }
            @Override public boolean inPip() { return activity.isInPictureInPictureMode(); }
            @Override public int requestedOrientation() { return activity.getRequestedOrientation(); }
            @Override public void setRequestedOrientation(int orientation) { activity.setRequestedOrientation(orientation); }
        };
    }

    public boolean available() {
        return host.rotatableDisplay() && eligible(host.configuration(), host.inMultiWindow(), host.inPip());
    }

    public boolean isLocked() {
        return locked;
    }

    public static boolean isReleaseMode(String mode) {
        return "release".equals(mode) || "unlock".equals(mode);
    }

    static boolean eligible(Configuration config, boolean multiWindow, boolean pip) {
        return !multiWindow && !pip && config.smallestScreenWidthDp > 0
                && (config.uiMode & Configuration.UI_MODE_TYPE_MASK) != Configuration.UI_MODE_TYPE_TELEVISION
                && (config.orientation == Configuration.ORIENTATION_PORTRAIT
                    || config.orientation == Configuration.ORIENTATION_LANDSCAPE);
    }

    static int targetOrientation(String mode, int currentOrientation) {
        if (mode == null) return ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;
        return switch (mode) {
            case "toggle" -> currentOrientation == Configuration.ORIENTATION_PORTRAIT
                    ? ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE
                    : ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT;
            case "landscape" -> ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE;
            case "portrait" -> ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT;
            case "lock" -> ActivityInfo.SCREEN_ORIENTATION_LOCKED;
            default -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;
        };
    }

    public boolean request(String mode) {
        if (isReleaseMode(mode)) {
            release();
            return true;
        }
        if (!available()) return false;
        Configuration config = host.configuration();
        int next = targetOrientation(mode, config.orientation);
        if (next == ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED) return false;
        if (previous == null) previous = host.requestedOrientation();
        if ("lock".equals(mode)) locked = true;
        host.setRequestedOrientation(next);
        return true;
    }

    public void release() {
        locked = false;
        if (previous == null) return;
        int request = previous;
        previous = null;
        host.setRequestedOrientation(request);
    }

    public void save(Bundle state) {
        if (previous != null) state.putInt(PREVIOUS, previous);
        if (locked) state.putBoolean(LOCKED, true);
    }
}
