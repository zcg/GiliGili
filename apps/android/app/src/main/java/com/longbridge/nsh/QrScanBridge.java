package com.longbridge.nsh;

import android.app.Activity;
import android.content.Intent;
import io.github.giligili.QrScannerActivity;

final class QrScanBridge {
    static final int SCAN_QR = 0x4751;
    private NshHostReply pending;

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

    void finish(int result, Intent data) {
        NshHostReply reply = pending;
        pending = null;
        if (reply == null) return;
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
