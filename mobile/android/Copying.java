package org.rustygui.gallery;

/** Copy and cut between the widget and the clipboard of the system, which may refuse. */
final class Copying {
    private Copying() {}

    interface Sides {
        /** Asks the widget with the focus. Whether it did anything. */
        boolean ask(boolean cut, int mods);
        /** What the last request copied. */
        String copied();
        /** Gives words to the system. Whether it took them. */
        boolean write(String words);
    }

    /**
     * Copies or cuts. Whether it happened: the system refuses more than about half a million
     * letters. So a cut copies first, and takes the words away only once they are safe.
     */
    static boolean run(Sides sides, boolean cut, int mods) {
        // Without the keys that were pressed, so that a program in a terminal hears of one cut.
        boolean asked = sides.ask(false, cut ? 0 : mods);
        String words = asked ? sides.copied() : "";
        if (!words.isEmpty() && !sides.write(words)) return false;
        return cut ? sides.ask(true, mods) : asked;
    }
}
