package com.longbridge.nsh;

import android.os.Bundle;

final class ImageTestProbe {
    private ImageTestProbe() {}
    static int activeRegions() { return 0; }
    static boolean bounded() { return false; }
    static Images.Image requestPrioritized(Images images, String uri, int target, int priority, int score, Images.Callback callback) {
        return images.request(uri, target, 0, 0, 0, false, callback);
    }
    static Bundle snapshot() { return new Bundle(); }
}
