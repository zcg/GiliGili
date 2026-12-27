package com.longbridge.nsh;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.os.Build;
import android.speech.RecognizerIntent;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

final class VoiceSearchBridge {
    static final int VOICE_SEARCH = 0x4756;
    private static final int MAX_PROMPT_LENGTH = 128;
    private static final int MAX_RESULT_LENGTH = 512;
    private NshHostReply pending;

    static Intent buildIntent(String prompt) {
        Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
        intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM);
        intent.putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1);
        if (prompt != null) {
            String trimmed = prompt.trim();
            if (!trimmed.isEmpty()) {
                if (trimmed.length() > MAX_PROMPT_LENGTH) {
                    trimmed = trimmed.substring(0, MAX_PROMPT_LENGTH);
                }
                intent.putExtra(RecognizerIntent.EXTRA_PROMPT, trimmed);
            }
        }
        return intent;
    }

    static boolean isAvailable(Context context) {
        if (context == null) return false;
        PackageManager pm = context.getPackageManager();
        if (pm == null) return false;
        Intent intent = buildIntent(null);
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                return !pm.queryIntentActivities(
                        intent,
                        PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_DEFAULT_ONLY)
                ).isEmpty();
            }
            return !queryLegacy(pm, intent).isEmpty();
        } catch (RuntimeException ignored) {
            return false;
        }
    }

    @SuppressWarnings("deprecation")
    private static List<ResolveInfo> queryLegacy(PackageManager pm, Intent intent) {
        return pm.queryIntentActivities(intent, PackageManager.MATCH_DEFAULT_ONLY);
    }

    static String promptFrom(Object value) {
        if (value instanceof String s) return s;
        if (value instanceof Map<?, ?> map && map.get("prompt") instanceof String s) return s;
        return null;
    }

    static String extractResult(int result, Intent data) {
        if (result != Activity.RESULT_OK || data == null) return null;
        try {
            ArrayList<String> matches = data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS);
            if (matches == null) return null;
            for (String candidate : matches) {
                if (candidate == null) continue;
                String trimmed = candidate.trim();
                if (!trimmed.isEmpty() && trimmed.length() <= MAX_RESULT_LENGTH) {
                    return trimmed;
                }
            }
            return null;
        } catch (RuntimeException ignored) {
            return null;
        }
    }

    static String errorCode(int result) {
        return switch (result) {
            case RecognizerIntent.RESULT_NO_MATCH -> "no_match";
            case RecognizerIntent.RESULT_NETWORK_ERROR -> "network";
            case RecognizerIntent.RESULT_AUDIO_ERROR -> "audio";
            default -> "failed";
        };
    }

    void start(Activity activity, Object value, NshHostReply reply) {
        if (pending != null) {
            reply.reject("busy");
            return;
        }
        if (!isAvailable(activity)) {
            reply.reject("unavailable");
            return;
        }
        Intent intent = buildIntent(promptFrom(value));
        pending = reply;
        try {
            activity.startActivityForResult(intent, VOICE_SEARCH);
        } catch (ActivityNotFoundException | SecurityException failure) {
            pending = null;
            reply.reject("unavailable");
        } catch (RuntimeException failure) {
            pending = null;
            reply.reject("failed");
        }
    }

    void finish(int result, Intent data) {
        NshHostReply reply = pending;
        pending = null;
        if (reply == null) return;
        if (result == Activity.RESULT_CANCELED) {
            reply.resolve(null);
            return;
        }
        if (result == Activity.RESULT_OK) {
            String text = extractResult(result, data);
            if (text != null) {
                reply.resolve(text);
            } else {
                reply.reject("no_match");
            }
            return;
        }
        reply.reject(errorCode(result));
    }
}
