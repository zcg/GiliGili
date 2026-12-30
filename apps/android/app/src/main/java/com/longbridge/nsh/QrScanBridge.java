package com.longbridge.nsh;

import android.app.Activity;
import android.content.Intent;
import io.github.giligili.QrScannerActivity;

final class QrScanBridge {
    static final int SCAN_QR = 0x4751;
    private NshHostReply pending;
    private boolean pasteOnFocus;

    void start(Activity activity, NshHostReply reply) {
        if (pending != null) {
            reply.reject("QR scanner already active");
            return;
        }
        Intent intent = new Intent(activity, QrScannerActivity.class);
        pending = reply;
        try {
            activity.startActivityForResult(intent, SCAN_QR);
        } catch (RuntimeException failure) {
            pending = null;
            reply.reject("Cannot open QR scanner");
        }
    }

    void onFocus() {
        if (pasteOnFocus) finish(QrScannerActivity.RESULT_PASTE, null, true);
    }

    void finish(int result, Intent data, boolean focused) {
        NshHostReply reply = pending;
        if (reply == null) return;
        pasteOnFocus = result == QrScannerActivity.RESULT_PASTE && !focused;
        if (pasteOnFocus) return;
        pending = null;
        if (result == QrScannerActivity.RESULT_PASTE) {
            reply.resolve(java.util.Collections.singletonMap("paste", true));
            return;
        }
        if (result == Activity.RESULT_OK && data != null) {
            String value = data.getStringExtra(QrScannerActivity.EXTRA_RESULT);
            if (value != null && !value.isEmpty() && value.length() <= 4096) {
                reply.resolve(value);
                return;
            }
        }
        reply.resolve(null);
    }
}
