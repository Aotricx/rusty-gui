package org.rustygui.gallery;

import android.icu.text.BreakIterator;
import android.os.Build;
import android.text.InputType;
import android.text.TextUtils;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.SurroundingText;
import java.nio.charset.StandardCharsets;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import static org.rustygui.gallery.Native.*;

/** Composing text stays provisional until the IME commits it. */
final class EditorConnection extends BaseInputConnection {
    private final RustView view;
    private final int session;
    private int version, start, end, candidateStart, candidateEnd;
    private int lastStart, lastEnd, lastCandidateStart = -1, lastCandidateEnd = -1;
    private boolean closed, changed;
    private String marked, document;
    private int kind;
    // A word that stood there already and is composed again: what it was, and where the caret stood.
    private String original;
    private int caret;

    EditorConnection(RustView view, int session) {
        super(view, true);
        this.view = view;
        this.session = session;
    }

    void configure(EditorInfo out) {
        kind = Native.editorKind();
        out.inputType = type(kind);
        out.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI
            | (kind == 1 || kind == MESSAGE || kind == CODE ? EditorInfo.IME_ACTION_NONE : EditorInfo.IME_ACTION_DONE);
        if (kind == CODE) out.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        if (refresh()) {
            out.initialSelStart = lastStart = start;
            out.initialSelEnd = lastEnd = end;
            if (Build.VERSION.SDK_INT >= 30) out.setInitialSurroundingText(document);
        } else {
            // Unknown and sensitive inputs do not publish text or offsets, and neither do keys.
            out.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
            out.initialSelStart = out.initialSelEnd = -1;
        }
    }

    // The kinds of mobile/ABI.md.
    private static final int MESSAGE = 2, CODE = 3;
    private static int type(int kind) {
        int text = InputType.TYPE_CLASS_TEXT;
        switch (kind) {
            case 0: return text;
            case 1: case MESSAGE: return text | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_AUTO_CORRECT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES;
            // The variation is how a keyboard learns that it may neither correct nor hold back keys.
            case CODE: return text | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
            case 5: return text | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS;
            case 6: return text | InputType.TYPE_TEXT_VARIATION_URI;
            case 7: return InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_SIGNED | InputType.TYPE_NUMBER_FLAG_DECIMAL;
            case 8: return InputType.TYPE_CLASS_NUMBER;
            default: return text | InputType.TYPE_TEXT_VARIATION_PASSWORD;
        }
    }

    private boolean active() { return !closed && view.current(this, session); }

    private boolean refresh() {
        if (session == 0 || !active()) {
            document = null;
            return false;
        }
        int next = Native.documentRevision();
        if (document != null && !changed && version == next) return true;
        version = next;
        changed = false;
        byte[] bytes = Native.document();
        document = null;
        if (bytes == null) return false;
        String text = new String(bytes, StandardCharsets.UTF_8);
        start = Native.selection(0);
        end = Native.selection(1);
        if (start < 0 || end < start || end > text.length()) return false;
        candidateStart = candidateEnd = -1;
        if (marked != null) {
            document = text.substring(0, start) + marked + text.substring(end);
            candidateStart = start;
            candidateEnd = start + marked.length();
            start = end = candidateEnd;
        } else {
            document = text;
        }
        return true;
    }

    void synchronizeSelection(InputMethodManager ime) {
        if (!refresh()) return;
        if (start == lastStart && end == lastEnd && candidateStart == lastCandidateStart
                && candidateEnd == lastCandidateEnd) return;
        ime.updateSelection(view, start, end, candidateStart, candidateEnd);
        lastStart = start;
        lastEnd = end;
        lastCandidateStart = candidateStart;
        lastCandidateEnd = candidateEnd;
    }

    private int left(int count) {
        int pos = start - Math.min(count, start);
        if (pos < start && Character.isLowSurrogate(document.charAt(pos))) pos++;
        return pos;
    }
    private int right(int count) {
        int pos = end + Math.min(count, document.length()-end);
        if (pos > end && Character.isHighSurrogate(document.charAt(pos-1))) pos--;
        return pos;
    }
    @Override public CharSequence getTextBeforeCursor(int length, int flags) {
        return length >= 0 && refresh() ? document.substring(left(length), start) : null;
    }
    @Override public CharSequence getTextAfterCursor(int length, int flags) {
        return length >= 0 && refresh() ? document.substring(end, right(length)) : null;
    }
    @Override public CharSequence getSelectedText(int flags) {
        return refresh() && start != end ? document.substring(start, end) : null;
    }
    @Override public SurroundingText getSurroundingText(int before, int after, int flags) {
        if (before < 0 || after < 0 || !refresh()) return null;
        int offset = left(before);
        return new SurroundingText(document.substring(offset, right(after)), start-offset, end-offset, offset);
    }
    @Override public int getCursorCapsMode(int modes) {
        return refresh() ? TextUtils.getCapsMode(document, start, modes) : 0;
    }
    @Override public boolean setSelection(int from, int to) {
        if (!refresh() || from < 0 || to < 0 || Math.max(from, to) > document.length()) return false;
        if (from == start && to == end) return true;
        if (marked != null) finishComposingText();
        changed = true;
        return view.send(Native.SELECT, Math.min(from, to), Math.max(from, to), 0, 0, 0, null);
    }
    @Override public boolean setComposingRegion(int from, int to) {
        if (marked != null) finishComposingText();
        if (!refresh() || from < 0 || to < 0) return false;
        int left = Math.min(Math.min(from, to), document.length()), right = Math.min(Math.max(from, to), document.length());
        if (left == right) return true;
        int stood = start == end ? start : right;
        String word = document.substring(left, right);
        changed = true;
        view.send(Native.SELECT, left, right, 0, 0, 0, null);
        view.simple(IME_START);
        caret = stood;
        original = marked = word;
        int inside = stood >= left && stood <= right ? stood - left : word.length();
        return view.send(PREEDIT, 0, 0, 0, inside + 1, 0, word);
    }
    @Override public boolean replaceText(int from, int to, CharSequence text, int position,
                                         android.view.inputmethod.TextAttribute attributes) {
        if (marked != null) finishComposingText();
        if (!refresh() || from < 0 || to < from || to > document.length()) return false;
        changed = true;
        view.send(COMMIT, from, to, 1, 0, 0, text.toString());
        return true;
    }
    @Override public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
        if (!refresh()) return null;
        ExtractedText all = new ExtractedText();
        all.text = document;
        all.partialStartOffset = all.partialEndOffset = -1;
        all.selectionStart = start;
        all.selectionEnd = end;
        return all;
    }
    @Override public void closeConnection() {
        if (closed) return;
        closed = true;
        document = marked = original = null;
        super.closeConnection();
    }
    @Override public boolean setComposingText(CharSequence text, int position) {
        if (!active()) return false;
        changed = true;
        if (marked == null) view.simple(IME_START);
        marked = text.toString();
        if (!marked.equals(original)) original = null;
        return view.text(PREEDIT, marked);
    }
    @Override public boolean finishComposingText() {
        if (marked == null) return true;
        if (original == null) return commitText(marked, 1);
        // Nothing was changed, so the text and the caret stay as they were.
        marked = original = null;
        changed = true;
        view.simple(CANCEL);
        return view.send(Native.SELECT, caret, caret, 0, 0, 0, null);
    }
    @Override public boolean commitText(CharSequence text, int position) {
        if (!active()) return false;
        changed = true;
        if (text.toString().equals("\n")) {
            finishComposingText();
            return enter();
        }
        boolean composing = marked != null;
        marked = original = null;
        return view.text(composing ? COMMIT : INPUT, text);
    }
    @Override public boolean deleteSurroundingText(int before, int after) {
        if (!active() || before < 0 || after < 0 || before > 4096 || after > 4096) return false;
        // Android counts UTF-16 units but each key removes one visible character. Without a
        // document there is nothing to measure, so send one key per unit.
        if (!refresh()) return erase(before, after, 0);
        int from = marked == null ? start : candidateStart;
        BreakIterator characters = BreakIterator.getCharacterInstance();
        characters.setText(document);
        int left = 0, right = 0;
        int stop = Math.max(0, from - before);
        for (int p = from; p > stop;) {
            int letter = characters.preceding(p);
            // Backspace takes the vowels of Hebrew and Arabic from their letter one by one.
            left += rightToLeft(letter, p) ? document.codePointCount(Math.max(letter, stop), p) : 1;
            p = letter;
        }
        for (int p = end; p < Math.min(document.length(), end + after); right++)
            p = characters.following(p);
        int selected = 0;
        if (marked == null)
            for (int p = start; p < end; selected++) p = characters.following(p);
        changed = true;
        return erase(left, right, selected);
    }
    private boolean rightToLeft(int from, int to) {
        for (int i = from; i < to; i++) {
            byte way = Character.getDirectionality(document.charAt(i));
            if (way == Character.DIRECTIONALITY_RIGHT_TO_LEFT || way == Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC)
                return true;
        }
        return false;
    }
    // A selection is kept: step out of it, erase around it, then select it again.
    private boolean erase(int before, int after, int selected) {
        if (before == 0 && after == 0) return true;
        if (selected > 0) view.key(KEY_DOWN, "ArrowLeft", 0);
        for (int i=0; i<before; i++) view.key(KEY_DOWN, "Backspace", 0);
        for (int i=0; i<selected; i++) view.key(KEY_DOWN, "ArrowRight", 0);
        for (int i=0; i<after; i++) view.key(KEY_DOWN, "Delete", 0);
        for (int i=0; i<selected; i++) view.key(KEY_DOWN, "ArrowLeft", 1);
        return true;
    }
    @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
        if (!active() || before < 0 || after < 0 || before > 4096 || after > 4096) return false;
        if (refresh()) {
            int from = marked == null ? start : candidateStart;
            before = from - document.offsetByCodePoints(from,
                -Math.min(before, document.codePointCount(0, from)));
            after = document.offsetByCodePoints(end,
                Math.min(after, document.codePointCount(end, document.length()))) - end;
        }
        return deleteSurroundingText(before, after);
    }
    // Where Enter sends, the key for a new line has to be one.
    private boolean enter() {
        int mods = kind == MESSAGE ? 1 : 0;
        view.key(KEY_DOWN, "Enter", mods);
        view.key(KEY_UP, "Enter", mods);
        return true;
    }
    @Override public boolean sendKeyEvent(KeyEvent e) {
        if (!active()) return false;
        if (e.getKeyCode() == KeyEvent.KEYCODE_ENTER && kind == MESSAGE && e.getMetaState() == 0)
            return e.getAction() != KeyEvent.ACTION_DOWN || enter();
        return handle(view, e);
    }
    @Override public boolean performEditorAction(int action) { return active() && enter(); }
    @Override public boolean performContextMenuAction(int id) {
        if (!active()) return false;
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
            | (event.isAltPressed() ? 4 : 0) | (event.isMetaPressed() ? 8 : 0)
            | (code >= KeyEvent.KEYCODE_NUMPAD_0 && code <= KeyEvent.KEYCODE_NUMPAD_RIGHT_PAREN ? 16 : 0);
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN, shortcut = (mods & 10) != 0;
        String keyName = name(code);
        if (keyName != null) return view.key(down ? KEY_DOWN : KEY_UP, keyName, mods);
        if (down && shortcut) {
            if (code == KeyEvent.KEYCODE_C) return view.clipboard(COPY, mods);
            if (code == KeyEvent.KEYCODE_X) return view.clipboard(CUT, mods);
            if (code == KeyEvent.KEYCODE_V) return view.clipboard(PASTE);
        }
        int cp = shortcut ? event.getUnicodeChar(0) : event.getUnicodeChar();
        if (!Character.isValidCodePoint(cp) || Character.isISOControl(cp)) return false;
        String key = new String(Character.toChars(cp));
        if (view.key(down ? KEY_DOWN : KEY_UP, key, mods)) return true;
        return down && !shortcut && view.text(INPUT, key);
    }
}
