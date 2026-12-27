package io.github.giligili;

import android.content.pm.ActivityInfo;
import android.content.res.Configuration;
import android.os.Bundle;

final class WindowRotationTest {
    private static final class FakeHost implements WindowRotation.Host {
        boolean rotatable = true;
        final Configuration config = new Configuration();
        boolean multiWindow;
        boolean pip;
        int requested = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED;

        FakeHost(int smallestWidthDp, int orientation) {
            config.uiMode = Configuration.UI_MODE_TYPE_NORMAL;
            config.smallestScreenWidthDp = smallestWidthDp;
            config.orientation = orientation;
        }

        @Override public boolean rotatableDisplay() { return rotatable; }
        @Override public Configuration configuration() { return config; }
        @Override public boolean inMultiWindow() { return multiWindow; }
        @Override public boolean inPip() { return pip; }
        @Override public int requestedOrientation() { return requested; }
        @Override public void setRequestedOrientation(int orientation) { requested = orientation; }
    }

    static void run() {
        Configuration config = new Configuration();
        config.smallestScreenWidthDp = 411;
        config.orientation = Configuration.ORIENTATION_PORTRAIT;
        if (!WindowRotation.eligible(config, false, false)) throw new AssertionError("phone portrait");
        config.orientation = Configuration.ORIENTATION_LANDSCAPE;
        if (!WindowRotation.eligible(config, false, false)) throw new AssertionError("phone landscape");
        if (WindowRotation.eligible(config, true, false)) throw new AssertionError("split screen");
        if (WindowRotation.eligible(config, false, true)) throw new AssertionError("picture in picture");
        config.uiMode = Configuration.UI_MODE_TYPE_TELEVISION | Configuration.UI_MODE_NIGHT_YES;
        if (WindowRotation.eligible(config, false, false)) throw new AssertionError("television");
        config.uiMode = Configuration.UI_MODE_TYPE_NORMAL;
        config.smallestScreenWidthDp = 600;
        if (!WindowRotation.eligible(config, false, false)) throw new AssertionError("tablet 600dp landscape");
        config.orientation = Configuration.ORIENTATION_PORTRAIT;
        if (!WindowRotation.eligible(config, false, false)) throw new AssertionError("tablet 600dp portrait");
        config.smallestScreenWidthDp = 840;
        if (!WindowRotation.eligible(config, false, false)) throw new AssertionError("tablet 840dp");
        if (WindowRotation.eligible(config, true, false)) throw new AssertionError("tablet split screen");
        if (WindowRotation.eligible(config, false, true)) throw new AssertionError("tablet pip");
        config.smallestScreenWidthDp = 0;
        if (WindowRotation.eligible(config, false, false)) throw new AssertionError("unknown width");

        if (WindowRotation.targetOrientation("toggle", Configuration.ORIENTATION_PORTRAIT)
                != ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE) throw new AssertionError("toggle portrait");
        if (WindowRotation.targetOrientation("toggle", Configuration.ORIENTATION_LANDSCAPE)
                != ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT) throw new AssertionError("toggle landscape");
        if (WindowRotation.targetOrientation("landscape", Configuration.ORIENTATION_PORTRAIT)
                != ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE) throw new AssertionError("explicit landscape from portrait");
        if (WindowRotation.targetOrientation("landscape", Configuration.ORIENTATION_LANDSCAPE)
                != ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE) throw new AssertionError("explicit landscape from landscape");
        if (WindowRotation.targetOrientation("portrait", Configuration.ORIENTATION_LANDSCAPE)
                != ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT) throw new AssertionError("explicit portrait");
        if (WindowRotation.targetOrientation("lock", Configuration.ORIENTATION_PORTRAIT)
                != ActivityInfo.SCREEN_ORIENTATION_LOCKED) throw new AssertionError("lock portrait");
        if (WindowRotation.targetOrientation("lock", Configuration.ORIENTATION_LANDSCAPE)
                != ActivityInfo.SCREEN_ORIENTATION_LOCKED) throw new AssertionError("lock landscape");
        if (WindowRotation.targetOrientation("unknown", Configuration.ORIENTATION_PORTRAIT)
                != ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED) throw new AssertionError("unknown mode");
        if (WindowRotation.targetOrientation(null, Configuration.ORIENTATION_PORTRAIT)
                != ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED) throw new AssertionError("null mode");

        if (!WindowRotation.isReleaseMode("release")) throw new AssertionError("release mode");
        if (!WindowRotation.isReleaseMode("unlock")) throw new AssertionError("unlock mode");
        if (WindowRotation.isReleaseMode("lock")) throw new AssertionError("lock is not release");

        FakeHost tablet = new FakeHost(800, Configuration.ORIENTATION_PORTRAIT);
        tablet.requested = ActivityInfo.SCREEN_ORIENTATION_FULL_USER;
        WindowRotation rotation = new WindowRotation(tablet, null);
        if (!rotation.available()) throw new AssertionError("tablet available");
        if (!rotation.request("toggle")) throw new AssertionError("tablet toggle to landscape");
        if (tablet.requested != ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE) throw new AssertionError("landscape requested");
        if (rotation.isLocked()) throw new AssertionError("toggle does not set lock");

        tablet.config.orientation = Configuration.ORIENTATION_LANDSCAPE;
        if (!rotation.request("lock")) throw new AssertionError("lock orientation");
        if (tablet.requested != ActivityInfo.SCREEN_ORIENTATION_LOCKED) throw new AssertionError("locked requested");
        if (!rotation.isLocked()) throw new AssertionError("locked flag");

        if (!rotation.request("toggle")) throw new AssertionError("toggle while locked");
        if (tablet.requested != ActivityInfo.SCREEN_ORIENTATION_USER_PORTRAIT) throw new AssertionError("toggle switches axis");
        if (!rotation.isLocked()) throw new AssertionError("remains locked after toggle");

        Bundle saved = new Bundle();
        rotation.save(saved);
        WindowRotation restored = new WindowRotation(tablet, saved);
        if (!restored.isLocked()) throw new AssertionError("restored locked flag");
        if (!restored.request("unlock")) throw new AssertionError("unlock restores");
        if (restored.isLocked()) throw new AssertionError("unlock clears flag");
        if (tablet.requested != ActivityInfo.SCREEN_ORIENTATION_FULL_USER) throw new AssertionError("previous orientation restored");

        if (!restored.request("lock")) throw new AssertionError("relock");
        tablet.multiWindow = true;
        if (restored.available()) throw new AssertionError("multiwindow disables rotation");
        if (restored.request("toggle")) throw new AssertionError("multiwindow rejects toggle");
        if (restored.request("lock")) throw new AssertionError("multiwindow rejects lock");
        if (!restored.request("release")) throw new AssertionError("release succeeds in multiwindow");
        if (restored.isLocked()) throw new AssertionError("release clears lock");
        if (tablet.requested != ActivityInfo.SCREEN_ORIENTATION_FULL_USER) throw new AssertionError("release restores previous");
    }
}
