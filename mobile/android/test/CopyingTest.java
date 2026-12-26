package org.rustygui.gallery;

import java.util.ArrayList;
import java.util.List;

/** Runs on any computer, without Android: mobile/android/test/unit.sh. */
public final class CopyingTest {
    /** A field with its text selected, and a clipboard that takes up to `room` letters. */
    private static final class Field implements Copying.Sides {
        String text, copied = "", board = "before";
        final int room;
        final boolean shell;
        final List<String> keys = new ArrayList<>();
        Field(String text, int room, boolean shell) { this.text = text; this.room = room; this.shell = shell; }
        @Override public boolean ask(boolean cut, int mods) {
            copied = "";
            if (shell) {
                // The marked words of a terminal can only be copied.
                if (!cut && !text.isEmpty()) copied = text;
                else keys.add(cut ? "x" : "c");
                return true;
            }
            copied = text;
            if (cut) text = "";
            return true;
        }
        @Override public boolean before() { return !shell && ask(false, 0); }
        @Override public String copied() { return copied; }
        @Override public boolean write(String words) {
            if (words.length() > room) return false;
            board = words;
            return true;
        }
    }

    private static void same(Object expected, Object found, String what) {
        if (!expected.equals(found)) throw new AssertionError(what + ": " + found + " instead of " + expected);
    }

    public static void main(String[] args) {
        Field field = new Field("a word", 100, false);
        same(true, Copying.run(field, false, 0), "copy");
        same("a word", field.text, "text after a copy");
        same("a word", field.board, "clipboard");
        field = new Field("a word", 100, false);
        same(true, Copying.run(field, true, 2), "cut");
        same("", field.text, "text after a cut");
        same("a word", field.board, "clipboard");
        for (boolean cut : new boolean[] {false, true}) {
            field = new Field("a long letter", 3, false);
            same(false, Copying.run(field, cut, 0), "refused");
            same("a long letter", field.text, "text the system did not take");
            same("before", field.board, "clipboard");
        }
        // The program in a terminal gets one key for one press.
        for (String marked : new String[] {"", "a line"}) {
            field = new Field(marked, 100, true);
            same(true, Copying.run(field, true, 2), "typed into a terminal");
            same(List.of("x"), field.keys, "keys");
            same("before", field.board, "clipboard");
        }
        System.out.println("copying: passed");
    }
}
