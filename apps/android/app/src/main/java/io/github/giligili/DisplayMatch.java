package io.github.giligili;

import android.app.Activity;
import android.content.Context;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.hardware.display.DisplayManager;
import android.os.Build;
import android.view.Display;
import android.view.Surface;
import android.view.Window;
import androidx.media3.common.C;
import androidx.media3.common.ColorInfo;
import androidx.media3.common.Format;
import androidx.media3.common.util.UnstableApi;
import java.lang.ref.WeakReference;
import java.util.WeakHashMap;

@UnstableApi
final class DisplayMatch {
    static final int STRATEGY_OFF = -1;
    static final int HDR_TYPE_NONE = 0;

    interface Host {
        boolean isTelevision();
        int matchContentFrameRatePreference();
        boolean isScreenHdr();
        int[] supportedHdrTypes();
        Object windowKey();
        int windowColorMode();
        void setWindowColorMode(int mode);
        boolean isSurfaceValid(Surface surface);
        void setSurfaceFrameRate(Surface surface, float fps, int compatibility, int strategy);
        void clearSurfaceFrameRate(Surface surface);
    }

    private static final WeakHashMap<Object, DisplayMatch> colorOwners = new WeakHashMap<>();
    private static final WeakHashMap<Surface, DisplayMatch> frameRateOwners = new WeakHashMap<>();

    private Host frameRateHost;
    private Host colorHost;
    private Object colorWindowKey;
    private int savedColorMode = ActivityInfo.COLOR_MODE_DEFAULT;
    private int appliedColorMode = ActivityInfo.COLOR_MODE_DEFAULT;
    private WeakReference<Surface> frameRateSurface;
    private float appliedFps;
    private int appliedStrategy = STRATEGY_OFF;

    static boolean isTelevision(Context context) {
        if (context == null) return false;
        Configuration config = context.getResources().getConfiguration();
        return (config.uiMode & Configuration.UI_MODE_TYPE_MASK) == Configuration.UI_MODE_TYPE_TELEVISION
                || context.getPackageManager().hasSystemFeature(PackageManager.FEATURE_LEANBACK);
    }

    static int exoChangeFrameRateStrategy(boolean television) {
        return television
                ? C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_OFF
                : C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_ONLY_IF_SEAMLESS;
    }

    static boolean eligible(boolean television, boolean attached, boolean foreground,
            boolean video, boolean pip, boolean multiWindow) {
        return television && attached && foreground && video && !pip && !multiWindow;
    }

    static float validFrameRate(double fps) {
        return Double.isFinite(fps) && fps >= 12.0 && fps <= 240.0 ? (float) fps : 0f;
    }

    static int frameRateStrategy(int userPreference) {
        return switch (userPreference) {
            case DisplayManager.MATCH_CONTENT_FRAMERATE_NEVER -> STRATEGY_OFF;
            case DisplayManager.MATCH_CONTENT_FRAMERATE_ALWAYS -> Surface.CHANGE_FRAME_RATE_ALWAYS;
            default -> Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS;
        };
    }

    static int hdrTypeForRange(String range) {
        if (range == null || range.isEmpty()) return HDR_TYPE_NONE;
        return switch (range.toLowerCase(java.util.Locale.ROOT)) {
            case "pq", "hdr10" -> Display.HdrCapabilities.HDR_TYPE_HDR10;
            case "hlg" -> Display.HdrCapabilities.HDR_TYPE_HLG;
            case "dv", "dolbyvision", "dolby_vision" -> Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION;
            default -> HDR_TYPE_NONE;
        };
    }

    static String rangeForFormat(Format format) {
        if (format == null) return "";
        if ("video/dolby-vision".equals(format.sampleMimeType)) return "dv";
        ColorInfo color = format.colorInfo;
        if (color == null) return "";
        return switch (color.colorTransfer) {
            case C.COLOR_TRANSFER_ST2084 -> "pq";
            case C.COLOR_TRANSFER_HLG -> "hlg";
            case C.COLOR_TRANSFER_SDR, C.COLOR_TRANSFER_SRGB -> "sdr";
            default -> "";
        };
    }

    static boolean supportsHdrType(boolean screenHdr, int[] supportedHdrTypes, int hdrType) {
        if (hdrType == HDR_TYPE_NONE || !screenHdr) return false;
        if (supportedHdrTypes == null || supportedHdrTypes.length == 0) return true;
        for (int candidate : supportedHdrTypes) {
            if (candidate == hdrType) return true;
            if (hdrType == Display.HdrCapabilities.HDR_TYPE_HDR10
                    && candidate == Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS) {
                return true;
            }
        }
        return false;
    }

    void apply(Activity activity, Surface surface, double fps, String range,
            boolean attached, boolean foreground, boolean video) {
        if (activity == null || activity.isDestroyed()) {
            restore();
            return;
        }
        Host host = new ActivityHost(activity);
        boolean ok = eligible(host.isTelevision(), attached, foreground, video,
                activity.isInPictureInPictureMode(), activity.isInMultiWindowMode());
        apply(host, surface, fps, range, ok);
    }

    void apply(Host host, Surface surface, double fps, String range, boolean eligible) {
        if (host == null || !eligible || !host.isTelevision()) {
            restore();
            return;
        }
        applyFrameRate(host, surface, fps);
        applyColorMode(host, range);
    }

    private void applyFrameRate(Host host, Surface surface, double rawFps) {
        float fps = validFrameRate(rawFps);
        int strategy = frameRateStrategy(host.matchContentFrameRatePreference());
        if (surface == null || !host.isSurfaceValid(surface) || fps <= 0f || strategy == STRATEGY_OFF) {
            clearFrameRate();
            return;
        }
        Surface previous = frameRateSurface == null ? null : frameRateSurface.get();
        if (previous != null && previous != surface) {
            clearFrameRate();
        }
        if (previous == surface && appliedFps == fps && appliedStrategy == strategy
                && frameRateOwners.get(surface) == this) {
            frameRateHost = host;
            return;
        }
        try {
            host.setSurfaceFrameRate(surface, fps, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE, strategy);
            frameRateOwners.put(surface, this);
            frameRateHost = host;
            frameRateSurface = new WeakReference<>(surface);
            appliedFps = fps;
            appliedStrategy = strategy;
        } catch (IllegalArgumentException | IllegalStateException ignored) {
            frameRateHost = null;
            frameRateSurface = null;
            appliedFps = 0f;
            appliedStrategy = STRATEGY_OFF;
        }
    }

    private void clearFrameRate() {
        Surface previous = frameRateSurface == null ? null : frameRateSurface.get();
        Host host = frameRateHost;
        frameRateHost = null;
        frameRateSurface = null;
        appliedFps = 0f;
        appliedStrategy = STRATEGY_OFF;
        if (previous == null || frameRateOwners.get(previous) != this) return;
        frameRateOwners.remove(previous);
        if (host != null && host.isSurfaceValid(previous)) {
            try {
                host.clearSurfaceFrameRate(previous);
            } catch (IllegalArgumentException | IllegalStateException ignored) {
            }
        }
    }

    private void applyColorMode(Host host, String range) {
        Object windowKey = host.windowKey();
        if (windowKey == null) {
            restoreColorMode();
            return;
        }
        int hdrType = hdrTypeForRange(range);
        boolean wantHdr = supportsHdrType(host.isScreenHdr(), host.supportedHdrTypes(), hdrType);
        if (!wantHdr) {
            restoreColorMode();
            return;
        }
        if (colorWindowKey != null && colorWindowKey != windowKey) {
            restoreColorMode();
        }
        int currentMode = host.windowColorMode();
        DisplayMatch currentOwner = colorOwners.get(windowKey);
        if (currentOwner != this) {
            savedColorMode = currentOwner != null && currentOwner.appliedColorMode == currentMode
                    ? currentOwner.savedColorMode : currentMode;
            colorOwners.put(windowKey, this);
            colorWindowKey = windowKey;
        } else if (currentMode != appliedColorMode) {
            savedColorMode = currentMode;
        }
        colorHost = host;
        appliedColorMode = ActivityInfo.COLOR_MODE_HDR;
        if (currentMode != ActivityInfo.COLOR_MODE_HDR) {
            host.setWindowColorMode(ActivityInfo.COLOR_MODE_HDR);
        }
    }

    private void restoreColorMode() {
        if (colorWindowKey == null) return;
        Object key = colorWindowKey;
        Host host = colorHost;
        int previous = savedColorMode;
        int applied = appliedColorMode;
        colorWindowKey = null;
        colorHost = null;
        savedColorMode = ActivityInfo.COLOR_MODE_DEFAULT;
        appliedColorMode = ActivityInfo.COLOR_MODE_DEFAULT;
        if (colorOwners.get(key) != this) return;
        colorOwners.remove(key);
        if (host == null || host.windowKey() != key) return;
        if (host.windowColorMode() != applied || previous == applied) return;
        host.setWindowColorMode(previous);
    }

    void restore() {
        clearFrameRate();
        restoreColorMode();
    }

    private static final class ActivityHost implements Host {
        private final Activity activity;
        private final boolean television;

        ActivityHost(Activity activity) {
            this.activity = activity;
            this.television = DisplayMatch.isTelevision(activity);
        }

        @Override public boolean isTelevision() { return television; }

        @Override public int matchContentFrameRatePreference() {
            DisplayManager manager = activity.getSystemService(DisplayManager.class);
            return manager == null
                    ? DisplayManager.MATCH_CONTENT_FRAMERATE_UNKNOWN
                    : manager.getMatchContentFrameRateUserPreference();
        }

        @Override public boolean isScreenHdr() {
            return activity.getResources().getConfiguration().isScreenHdr();
        }

        @Override public int[] supportedHdrTypes() {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) return new int[0];
            Display display = activity.getDisplay();
            if (display == null) return new int[0];
            Display.Mode mode = display.getMode();
            return mode == null ? new int[0] : mode.getSupportedHdrTypes();
        }

        @Override public Object windowKey() {
            return activity.isDestroyed() ? null : activity.getWindow();
        }

        @Override public int windowColorMode() {
            Window window = activity.getWindow();
            return window == null ? ActivityInfo.COLOR_MODE_DEFAULT : window.getColorMode();
        }

        @Override public void setWindowColorMode(int mode) {
            Window window = activity.getWindow();
            if (window != null && !activity.isDestroyed()) window.setColorMode(mode);
        }

        @Override public boolean isSurfaceValid(Surface surface) {
            return surface != null && surface.isValid();
        }

        @Override public void setSurfaceFrameRate(Surface surface, float fps, int compatibility, int strategy) {
            surface.setFrameRate(fps, compatibility, strategy);
        }

        @Override public void clearSurfaceFrameRate(Surface surface) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                surface.clearFrameRate();
            } else {
                surface.setFrameRate(0f, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
                        Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS);
            }
        }
    }
}
