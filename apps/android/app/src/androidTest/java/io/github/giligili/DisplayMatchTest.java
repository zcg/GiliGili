package io.github.giligili;

import android.content.pm.ActivityInfo;
import android.graphics.SurfaceTexture;
import android.hardware.display.DisplayManager;
import android.view.Display;
import android.view.Surface;
import androidx.media3.common.C;
import androidx.media3.common.ColorInfo;
import androidx.media3.common.Format;
import androidx.media3.common.util.UnstableApi;

@UnstableApi
final class DisplayMatchTest {
    private static final class FakeHost implements DisplayMatch.Host {
        boolean television = true;
        int preference = DisplayManager.MATCH_CONTENT_FRAMERATE_SEAMLESSS_ONLY;
        boolean screenHdr = true;
        int[] supportedHdrTypes = new int[0];
        Object windowKey = new Object();
        int colorMode = ActivityInfo.COLOR_MODE_DEFAULT;
        int colorModeWrites;
        boolean surfaceValid = true;
        Surface lastSurface;
        float lastFps;
        int lastCompatibility;
        int lastStrategy = DisplayMatch.STRATEGY_OFF;
        int setFrameRateCalls;
        int clearFrameRateCalls;

        @Override public boolean isTelevision() { return television; }
        @Override public int matchContentFrameRatePreference() { return preference; }
        @Override public boolean isScreenHdr() { return screenHdr; }
        @Override public int[] supportedHdrTypes() { return supportedHdrTypes; }
        @Override public Object windowKey() { return windowKey; }
        @Override public int windowColorMode() { return colorMode; }
        @Override public void setWindowColorMode(int mode) {
            colorMode = mode;
            colorModeWrites++;
        }
        @Override public boolean isSurfaceValid(Surface surface) { return surfaceValid && surface != null; }
        @Override public void setSurfaceFrameRate(Surface surface, float fps, int compatibility, int strategy) {
            lastSurface = surface;
            lastFps = fps;
            lastCompatibility = compatibility;
            lastStrategy = strategy;
            setFrameRateCalls++;
        }
        @Override public void clearSurfaceFrameRate(Surface surface) {
            lastSurface = surface;
            lastFps = 0f;
            lastStrategy = DisplayMatch.STRATEGY_OFF;
            clearFrameRateCalls++;
        }
    }

    static void run() {
        require(DisplayMatch.eligible(true, true, true, true, false, false), "tv eligible");
        require(!DisplayMatch.eligible(false, true, true, true, false, false), "phone ineligible");
        require(!DisplayMatch.eligible(true, false, true, true, false, false), "detached ineligible");
        require(!DisplayMatch.eligible(true, true, false, true, false, false), "background ineligible");
        require(!DisplayMatch.eligible(true, true, true, false, false, false), "audio-only ineligible");
        require(!DisplayMatch.eligible(true, true, true, true, true, false), "pip ineligible");
        require(!DisplayMatch.eligible(true, true, true, true, false, true), "multiwindow ineligible");

        require(DisplayMatch.exoChangeFrameRateStrategy(true) == C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_OFF,
                "tv delegates surface frame rate to DisplayMatch");
        require(DisplayMatch.exoChangeFrameRateStrategy(false) == C.VIDEO_CHANGE_FRAME_RATE_STRATEGY_ONLY_IF_SEAMLESS,
                "non-tv keeps Media3 default");

        require(Math.abs(DisplayMatch.validFrameRate(23.976) - 23.976f) < 0.001f, "23.976 valid");
        require(DisplayMatch.validFrameRate(24) == 24f, "24 valid");
        require(DisplayMatch.validFrameRate(59.94) > 59.9f, "59.94 valid");
        require(DisplayMatch.validFrameRate(120) == 120f, "120 valid");
        require(DisplayMatch.validFrameRate(0) == 0f, "0 invalid");
        require(DisplayMatch.validFrameRate(-24) == 0f, "negative invalid");
        require(DisplayMatch.validFrameRate(5) == 0f, "below 12 invalid");
        require(DisplayMatch.validFrameRate(300) == 0f, "above 240 invalid");
        require(DisplayMatch.validFrameRate(Double.NaN) == 0f, "NaN invalid");
        require(DisplayMatch.validFrameRate(Double.POSITIVE_INFINITY) == 0f, "Inf invalid");

        require(DisplayMatch.frameRateStrategy(DisplayManager.MATCH_CONTENT_FRAMERATE_NEVER) == DisplayMatch.STRATEGY_OFF,
                "never disables");
        require(DisplayMatch.frameRateStrategy(DisplayManager.MATCH_CONTENT_FRAMERATE_SEAMLESSS_ONLY)
                == Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS, "seamless only");
        require(DisplayMatch.frameRateStrategy(DisplayManager.MATCH_CONTENT_FRAMERATE_UNKNOWN)
                == Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS, "unknown defaults seamless");
        require(DisplayMatch.frameRateStrategy(DisplayManager.MATCH_CONTENT_FRAMERATE_ALWAYS)
                == Surface.CHANGE_FRAME_RATE_ALWAYS, "always strategy");

        require(DisplayMatch.hdrTypeForRange("pq") == Display.HdrCapabilities.HDR_TYPE_HDR10, "pq");
        require(DisplayMatch.hdrTypeForRange("hdr10") == Display.HdrCapabilities.HDR_TYPE_HDR10, "hdr10");
        require(DisplayMatch.hdrTypeForRange("hlg") == Display.HdrCapabilities.HDR_TYPE_HLG, "hlg");
        require(DisplayMatch.hdrTypeForRange("dv") == Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION, "dv");
        require(DisplayMatch.hdrTypeForRange("sdr") == DisplayMatch.HDR_TYPE_NONE, "sdr");
        require(DisplayMatch.hdrTypeForRange("") == DisplayMatch.HDR_TYPE_NONE, "empty");

        require("pq".equals(DisplayMatch.rangeForFormat(new Format.Builder()
                .setColorInfo(new ColorInfo.Builder().setColorTransfer(C.COLOR_TRANSFER_ST2084).build())
                .build())), "exo pq");
        require("hlg".equals(DisplayMatch.rangeForFormat(new Format.Builder()
                .setColorInfo(new ColorInfo.Builder().setColorTransfer(C.COLOR_TRANSFER_HLG).build())
                .build())), "exo hlg");
        require("dv".equals(DisplayMatch.rangeForFormat(new Format.Builder()
                .setSampleMimeType("video/dolby-vision").build())), "exo dv");

        require(DisplayMatch.supportsHdrType(true, new int[0], Display.HdrCapabilities.HDR_TYPE_HDR10),
                "empty list trusts isScreenHdr");
        require(!DisplayMatch.supportsHdrType(false, new int[] { Display.HdrCapabilities.HDR_TYPE_HDR10 },
                Display.HdrCapabilities.HDR_TYPE_HDR10), "non-hdr screen");
        require(DisplayMatch.supportsHdrType(true, new int[] { Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS },
                Display.HdrCapabilities.HDR_TYPE_HDR10), "hdr10+ satisfies hdr10");
        require(!DisplayMatch.supportsHdrType(true, new int[] { Display.HdrCapabilities.HDR_TYPE_HLG },
                Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION), "unsupported dv rejected");

        SurfaceTexture tex1 = new SurfaceTexture(0);
        SurfaceTexture tex2 = new SurfaceTexture(0);
        Surface surface1 = new Surface(tex1);
        Surface surface2 = new Surface(tex2);
        try {
            FakeHost host = new FakeHost();
            DisplayMatch match = new DisplayMatch();

            host.television = false;
            match.apply(host, surface1, 24.0, "pq", true);
            require(host.setFrameRateCalls == 0 && host.colorModeWrites == 0, "phone no-op");

            host.television = true;
            host.preference = DisplayManager.MATCH_CONTENT_FRAMERATE_ALWAYS;
            host.supportedHdrTypes = new int[] { Display.HdrCapabilities.HDR_TYPE_HDR10 };
            match.apply(host, surface1, 23.976, "pq", true);
            require(host.setFrameRateCalls == 1 && host.lastSurface == surface1
                    && Math.abs(host.lastFps - 23.976f) < 0.001f
                    && host.lastCompatibility == Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE
                    && host.lastStrategy == Surface.CHANGE_FRAME_RATE_ALWAYS, "tv 23.976 always");
            require(host.colorMode == ActivityInfo.COLOR_MODE_HDR && host.colorModeWrites == 1, "tv hdr color mode");

            match.apply(host, surface1, 23.976, "pq", true);
            require(host.setFrameRateCalls == 1 && host.colorModeWrites == 1, "deduplicated repeat");

            match.apply(host, surface1, 60.0, "sdr", true);
            require(host.setFrameRateCalls == 2 && host.lastFps == 60f, "track switch fps");
            require(host.colorMode == ActivityInfo.COLOR_MODE_DEFAULT && host.colorModeWrites == 2, "sdr restores mode");

            host.preference = DisplayManager.MATCH_CONTENT_FRAMERATE_NEVER;
            match.apply(host, surface1, 24.0, "hlg", true);
            require(host.clearFrameRateCalls == 1 && host.setFrameRateCalls == 2, "never clears frame rate");
            require(host.colorMode == ActivityInfo.COLOR_MODE_DEFAULT, "unsupported hlg stays default");

            host.preference = DisplayManager.MATCH_CONTENT_FRAMERATE_SEAMLESSS_ONLY;
            host.supportedHdrTypes = new int[0];
            match.apply(host, surface1, 50.0, "hlg", true);
            require(host.setFrameRateCalls == 3 && host.lastStrategy == Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS,
                    "seamless strategy applied");
            require(host.colorMode == ActivityInfo.COLOR_MODE_HDR, "hlg color mode applied");

            match.apply(host, surface2, 50.0, "hlg", true);
            require(host.clearFrameRateCalls == 2 && host.setFrameRateCalls == 4 && host.lastSurface == surface2,
                    "surface swap clears previous and applies new");

            DisplayMatch second = new DisplayMatch();
            second.apply(host, surface2, 24.0, "pq", true);
            int clearsBefore = host.clearFrameRateCalls;
            match.restore();
            require(host.colorMode == ActivityInfo.COLOR_MODE_HDR && host.clearFrameRateCalls == clearsBefore,
                    "old owner restore does not clobber new owner");
            second.restore();
            require(host.colorMode == ActivityInfo.COLOR_MODE_DEFAULT && host.clearFrameRateCalls == clearsBefore + 1,
                    "new owner restore resets original mode and frame rate");

            FakeHost window1 = new FakeHost();
            FakeHost window2 = new FakeHost();
            DisplayMatch switcher = new DisplayMatch();
            switcher.apply(window1, surface1, 24.0, "pq", true);
            require(window1.colorMode == ActivityInfo.COLOR_MODE_HDR, "window1 enters hdr");
            switcher.apply(window2, surface2, 24.0, "pq", true);
            require(window1.colorMode == ActivityInfo.COLOR_MODE_DEFAULT, "window1 restored on hdr switch");
            require(window2.colorMode == ActivityInfo.COLOR_MODE_HDR, "window2 enters hdr");
            FakeHost window3 = new FakeHost();
            switcher.apply(window3, surface1, 60.0, "sdr", true);
            require(window2.colorMode == ActivityInfo.COLOR_MODE_DEFAULT, "window2 restored on sdr switch");
            require(window3.colorMode == ActivityInfo.COLOR_MODE_DEFAULT, "window3 stays sdr");
            switcher.apply(window1, surface1, 24.0, "pq", true);
            FakeHost nullWindow = new FakeHost();
            nullWindow.windowKey = null;
            switcher.apply(nullWindow, surface1, 24.0, "pq", true);
            require(window1.colorMode == ActivityInfo.COLOR_MODE_DEFAULT, "window1 restored on null window");
            switcher.restore();
        } finally {
            surface1.release();
            surface2.release();
            tex1.release();
            tex2.release();
        }
    }

    private static void require(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }
}
