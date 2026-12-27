package com.longbridge.nsh;

import android.app.Activity;
import android.content.Intent;
import android.speech.RecognizerIntent;
import android.view.KeyEvent;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

public final class KeyboardTest {
    private static KeyEvent down(int code, int meta) {
        return new KeyEvent(0, 0, KeyEvent.ACTION_DOWN, code, 0, meta);
    }

    public static void run() {
        check("secondary-b", Keyboard.chord(down(KeyEvent.KEYCODE_B, KeyEvent.META_CTRL_ON)), "ctrl-b");
        check("secondary-f", Keyboard.chord(down(KeyEvent.KEYCODE_F, KeyEvent.META_CTRL_ON)), "ctrl-f");
        check("secondary-r", Keyboard.chord(down(KeyEvent.KEYCODE_F5, 0)), "f5");
        check("alt-left", Keyboard.chord(down(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.META_ALT_ON)), "alt-left");
        check("alt-right", Keyboard.chord(down(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.META_ALT_ON)), "alt-right");
        check("alt-right", Keyboard.chord(down(KeyEvent.KEYCODE_FORWARD, 0)), "forward button");
        check("b", Keyboard.chord(down(KeyEvent.KEYCODE_B, 0)), "player sidebar");
        check("shift-/", Keyboard.chord(down(KeyEvent.KEYCODE_SLASH, KeyEvent.META_SHIFT_ON)), "help");

        if (Keyboard.keepInEditor(KeyEvent.KEYCODE_TAB, false)) throw new AssertionError("single-line tab");
        if (Keyboard.keepInEditor(KeyEvent.KEYCODE_TAB, true)) throw new AssertionError("multiline tab");
        if (Keyboard.keepInEditor(KeyEvent.KEYCODE_ESCAPE, false)) throw new AssertionError("single-line escape");
        if (Keyboard.keepInEditor(KeyEvent.KEYCODE_ESCAPE, true)) throw new AssertionError("multiline escape");
        if (Keyboard.keepInEditor(KeyEvent.KEYCODE_DPAD_DOWN, false)) throw new AssertionError("single-line down");
        if (!Keyboard.keepInEditor(KeyEvent.KEYCODE_DPAD_DOWN, true)) throw new AssertionError("multiline down");
        if (!Keyboard.keepInEditor(KeyEvent.KEYCODE_DPAD_UP, false)) throw new AssertionError("single-line up");
        if (!Keyboard.keepInEditor(KeyEvent.KEYCODE_SPACE, false)) throw new AssertionError("editor space");

        if (!MainActivity.shouldHideSystemBars(true, false, false)) throw new AssertionError("fullscreen hides bars");
        if (MainActivity.shouldHideSystemBars(false, false, false)) throw new AssertionError("non-fullscreen shows bars");
        if (MainActivity.shouldHideSystemBars(true, true, false)) throw new AssertionError("multi-window keeps bars");
        if (MainActivity.shouldHideSystemBars(true, false, true)) throw new AssertionError("pip keeps bars");

        if (MainActivity.supportsKeyboardNavigation(false, 412)) throw new AssertionError("phone disables keyboard nav");
        if (MainActivity.supportsKeyboardNavigation(false, 599)) throw new AssertionError("narrow handheld disables keyboard nav");
        if (!MainActivity.supportsKeyboardNavigation(false, 600)) throw new AssertionError("tablet enables keyboard nav");
        if (!MainActivity.supportsKeyboardNavigation(true, 540)) throw new AssertionError("tv enables keyboard nav");

        Intent voiceIntent = VoiceSearchBridge.buildIntent("  请说出搜索内容  ");
        check(RecognizerIntent.ACTION_RECOGNIZE_SPEECH, voiceIntent.getAction(), "voice action");
        check(RecognizerIntent.LANGUAGE_MODEL_FREE_FORM, voiceIntent.getStringExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL), "voice language model");
        check("请说出搜索内容", voiceIntent.getStringExtra(RecognizerIntent.EXTRA_PROMPT), "voice prompt");
        if (voiceIntent.getIntExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 0) != 1) throw new AssertionError("voice max results");
        if (VoiceSearchBridge.buildIntent("   ").hasExtra(RecognizerIntent.EXTRA_PROMPT)) throw new AssertionError("blank voice prompt");
        check("提示", VoiceSearchBridge.promptFrom(Map.of("prompt", "提示")), "voice map prompt");
        check("直传", VoiceSearchBridge.promptFrom("直传"), "voice string prompt");
        if (VoiceSearchBridge.promptFrom(null) != null) throw new AssertionError("null voice prompt");
        if (VoiceSearchBridge.isAvailable(null)) throw new AssertionError("null context voice availability");

        Intent matches = new Intent();
        matches.putStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS, new ArrayList<>(List.of("   ", " 鬼畜 ")));
        check("鬼畜", VoiceSearchBridge.extractResult(Activity.RESULT_OK, matches), "voice extract first non-blank");
        if (VoiceSearchBridge.extractResult(Activity.RESULT_CANCELED, matches) != null) throw new AssertionError("canceled voice result");
        Intent emptyMatches = new Intent();
        emptyMatches.putStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS, new ArrayList<>(List.of("  ")));
        if (VoiceSearchBridge.extractResult(Activity.RESULT_OK, emptyMatches) != null) throw new AssertionError("blank voice matches");
        check("no_match", VoiceSearchBridge.errorCode(RecognizerIntent.RESULT_NO_MATCH), "voice no_match");
        check("network", VoiceSearchBridge.errorCode(RecognizerIntent.RESULT_NETWORK_ERROR), "voice network");
        check("audio", VoiceSearchBridge.errorCode(RecognizerIntent.RESULT_AUDIO_ERROR), "voice audio");
        check("failed", VoiceSearchBridge.errorCode(RecognizerIntent.RESULT_SERVER_ERROR), "voice server error");
    }

    private static void check(String expected, String actual, String label) {
        if (!expected.equals(actual)) throw new AssertionError(label + ": expected " + expected + ", got " + actual);
    }
}
