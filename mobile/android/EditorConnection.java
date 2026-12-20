package org.rustygui.gallery;

import android.text.InputType;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import static org.rustygui.gallery.Native.*;

/** Composing text stays provisional until the IME commits it. */
final class EditorConnection extends BaseInputConnection {
    private final RustView view;
    private String marked;

    EditorConnection(RustView view, EditorInfo out) {
        super(view, true);
        this.view = view;
        out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE;
        out.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_ACTION_NONE;
    }

    @Override public boolean setComposingText(CharSequence text, int position) {
        if (marked == null) view.simple(IME_START);
        marked = text.toString();
        return view.text(PREEDIT, marked);
    }
    @Override public boolean finishComposingText() {
        return marked == null || commitText(marked, 1);
    }
    @Override public boolean commitText(CharSequence text, int position) {
        boolean composing = marked != null;
        marked = null;
        return view.text(composing ? COMMIT : INPUT, text);
    }
    @Override public boolean deleteSurroundingText(int before, int after) {
        if (before < 0 || after < 0 || before > 4096 || after > 4096) return false;
        for (int i=0; i<before; i++) view.key(KEY_DOWN, "Backspace", 0);
        for (int i=0; i<after; i++) view.key(KEY_DOWN, "Delete", 0);
        return true;
    }
    @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
        return deleteSurroundingText(before, after);
    }
    @Override public boolean sendKeyEvent(KeyEvent e) { return handle(view, e); }
    @Override public boolean performEditorAction(int action) { return view.key(KEY_DOWN, "Enter", 0); }
    @Override public boolean performContextMenuAction(int id) {
        if (id == android.R.id.selectAll) return view.key(KEY_DOWN, "a", 2);
        if (id == android.R.id.copy) return view.clipboard(COPY);
        if (id == android.R.id.cut) return view.clipboard(CUT);
        if (id == android.R.id.paste) return view.clipboard(PASTE);
        return false;
    }

    private static String name(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_DEL: return "Backspace";
            case KeyEvent.KEYCODE_FORWARD_DEL: return "Delete";
            case KeyEvent.KEYCODE_DPAD_LEFT: return "ArrowLeft";
            case KeyEvent.KEYCODE_DPAD_RIGHT: return "ArrowRight";
            case KeyEvent.KEYCODE_DPAD_UP: return "ArrowUp";
            case KeyEvent.KEYCODE_DPAD_DOWN: return "ArrowDown";
            case KeyEvent.KEYCODE_DPAD_CENTER: case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER: return "Enter";
            case KeyEvent.KEYCODE_TAB: return "Tab";
            case KeyEvent.KEYCODE_ESCAPE: return "Escape";
            case KeyEvent.KEYCODE_PAGE_UP: return "PageUp";
            case KeyEvent.KEYCODE_PAGE_DOWN: return "PageDown";
            case KeyEvent.KEYCODE_MOVE_HOME: return "Home";
            case KeyEvent.KEYCODE_MOVE_END: return "End";
            default: return null;
        }
    }

    static boolean handle(RustView view, KeyEvent event) {
        int code = event.getKeyCode();
        int mods = (event.isShiftPressed() ? 1 : 0) | (event.isCtrlPressed() ? 2 : 0)
            | (event.isAltPressed() ? 4 : 0) | (event.isMetaPressed() ? 8 : 0);
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN, shortcut = (mods & 10) != 0;
        String keyName = name(code);
        if (keyName != null) return view.key(down ? KEY_DOWN : KEY_UP, keyName, mods);
        if (down && shortcut) {
            if (code == KeyEvent.KEYCODE_C) return view.clipboard(COPY);
            if (code == KeyEvent.KEYCODE_X) return view.clipboard(CUT);
            if (code == KeyEvent.KEYCODE_V) return view.clipboard(PASTE);
        }
        int cp = shortcut ? event.getUnicodeChar(0) : event.getUnicodeChar();
        if (!Character.isValidCodePoint(cp) || Character.isISOControl(cp)) return false;
        String key = new String(Character.toChars(cp));
        if (view.key(down ? KEY_DOWN : KEY_UP, key, mods)) return true;
        return down && !shortcut && view.text(INPUT, key);
    }
}
