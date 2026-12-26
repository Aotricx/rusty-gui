package org.rustygui.imecheck;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.SurroundingText;

/** Exercises the actual Android InputConnection against the running Rust widget. */
public final class InputTest extends Instrumentation {
    private View editor;

    @Override public void onCreate(Bundle args) { super.onCreate(args); start(); }

    private static void require(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }

    private static View locate(View root) {
        if (root.onCheckIsTextEditor()) return root;
        if (root instanceof ViewGroup) {
            ViewGroup group = (ViewGroup)root;
            for (int i=0; i<group.getChildCount(); i++) {
                View v = locate(group.getChildAt(i));
                if (v != null) return v;
            }
        }
        return null;
    }

    @Override public void onStart() {
        Bundle report = new Bundle();
        try {
            String app = getTargetContext().getPackageName();
            Activity activity = startActivitySync(new Intent().setClassName(app, app + ".GalleryActivity")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            waitForIdleSync();
            // Tab through the actual keyboard traversal order, independent of screen dimensions.
            for (int i=0; i<35 && editor==null; i++) {
                sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_TAB);
                waitForIdleSync();
                runOnMainSync(() -> editor = locate(activity.getWindow().getDecorView()));
            }
            require(editor != null, "keyboard did not reach an editable field");
            final StringBuilder failure = new StringBuilder();
            runOnMainSync(() -> {
                try { check(); }
                catch (Throwable error) { failure.append(error); }
            });
            require(failure.length()==0, failure.toString());
            // A relaunch may initialize before the finished activity is destroyed.
            activity.finish();
            Activity again = startActivitySync(new Intent().setClassName(app, app + ".GalleryActivity")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            waitForIdleSync();
            editor = null;
            for (int i=0; i<35 && editor==null; i++) {
                sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_TAB);
                waitForIdleSync();
                runOnMainSync(() -> editor = locate(again.getWindow().getDecorView()));
            }
            require(editor != null, "relaunched activity ignored input");
            report.putString("status", "ime-passed");
            finish(Activity.RESULT_OK, report);
        } catch (Throwable error) {
            report.putString("failure", error.toString());
            finish(Activity.RESULT_CANCELED, report);
        }
    }

    private void check() {
        EditorInfo info = new EditorInfo();
        InputConnection input = editor.onCreateInputConnection(info);
        require(info.initialSelStart >= 0 && info.initialSelEnd >= 0, "missing initial offsets");
        require(input.performContextMenuAction(android.R.id.selectAll), "select-all failed");
        require(input.commitText("A😀é",1), "commit failed");
        require("A😀é".contentEquals(input.getTextBeforeCursor(10,0)), "missing committed text");
        require("é".contentEquals(input.getTextBeforeCursor(2,0)), "split a surrogate");
        require(input.setSelection(0,0) && "A😀é".contentEquals(input.getTextAfterCursor(10,0)), "caret did not move");
        require(input.setSelection(4,4), "caret did not return");
        input.sendKeyEvent(new android.view.KeyEvent(android.view.KeyEvent.ACTION_DOWN,
            android.view.KeyEvent.KEYCODE_DPAD_LEFT));
        require("é".contentEquals(input.getTextAfterCursor(10,0)), "wrong text after cursor");
        require(input.performContextMenuAction(android.R.id.selectAll), "select-all failed");
        require("A😀é".contentEquals(input.getSelectedText(0)), "selection not available");
        SurroundingText region = input.getSurroundingText(10,10,0);
        require(region.getSelectionStart()==0 && region.getSelectionEnd()==4, "bad UTF-16 offsets");
        require(input.setComposingText("仮",1), "composition failed");
        require("仮".contentEquals(input.getTextBeforeCursor(5,0)), "preedit did not replace selection");
        require(input.commitText("確",1), "commit composition failed");
        require("確".contentEquals(input.getTextBeforeCursor(10,0)), "stale composition");
        EditorInfo next = new EditorInfo();
        InputConnection fresh = editor.onCreateInputConnection(next);
        require(next.initialSelStart == 1 && next.initialSelEnd == 1, "wrong restored offsets");
        require("確".contentEquals(next.getInitialTextBeforeCursor(1,0)), "wrong initial document");
        require(input.getSelectedText(0)==null && input.getTextBeforeCursor(10,0)==null,
            "closed input returned document data");
        // Android counts UTF-16 units: an emoji is two, and one deletion.
        require(fresh.performContextMenuAction(android.R.id.selectAll), "select-all failed");
        require(fresh.commitText("a😀",1), "emoji commit failed");
        require(fresh.deleteSurroundingText(2,0), "delete failed");
        require("a".contentEquals(fresh.getTextBeforeCursor(10,0)), "deleted past the emoji");
        // Backspace leaves an Arabic letter without its vowel first, and a keyboard may take both.
        require(fresh.commitText("\u0628\u064e",1) && fresh.deleteSurroundingText(2,0), "delete failed");
        require("a".contentEquals(fresh.getTextBeforeCursor(10,0)), "an Arabic letter stayed");
        // A word that stands there is taken up again, and left as it was or corrected.
        require(fresh.commitText(" helo world",1), "commit failed");
        require(fresh.setComposingRegion(2,6) && fresh.finishComposingText(), "word not taken up");
        require("a helo world".contentEquals(fresh.getExtractedText(new ExtractedTextRequest(), 0).text), "word changed");
        require(fresh.setComposingRegion(2,6) && fresh.setComposingText("hello",1) && fresh.finishComposingText(), "word not corrected");
        require("a hello world".contentEquals(fresh.getExtractedText(new ExtractedTextRequest(), 0).text), "correction lost");
        // Of a long text the keyboard gets the part around the caret.
        require(fresh.performContextMenuAction(android.R.id.selectAll), "select-all failed");
        require(fresh.commitText("好".repeat(22000), 1), "large commit failed");
        require("好".contentEquals(fresh.getTextBeforeCursor(1,0)), "no context in a long text");
        require(fresh.getTextBeforeCursor(22000,0).length() < 9000, "all of a long text was shared");
        fresh.closeConnection();
    }
}
