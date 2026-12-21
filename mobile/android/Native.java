package org.rustygui.gallery;

import android.graphics.Paint;
import android.graphics.Typeface;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

final class Native {
    static { System.loadLibrary("portable"); }
    // init returns a token. destroy ignores one that a newer init has replaced.
    static native int init(boolean dark, boolean reduced);
    static native void destroy(int token);
    static native int resize(float width, float height, float density, boolean compact);
    static native int frame();
    static native int event(int kind, float x, float y, float a, float b, int mods, byte[] text);
    static native ByteBuffer commands();
    static native byte[] access();
    static native int revision();
    static native int editorId();
    static native int documentRevision();
    static native int selection(int edge);
    static native byte[] document();
    static native boolean upload(android.graphics.Bitmap target, int id, ByteBuffer data, int offset);
    static native byte[] clipboard();

    static final int HANDLED = 1, DIRTY = 2, TICK = 4, EDITING = 8, COPIED = 16;
    static final int TICK_EVENT = 0, MOVE = 1, DOWN = 2, UP = 3, SCROLL = 4, BEGIN = 5, END = 6,
        KEY_DOWN = 7, KEY_UP = 8, INPUT = 9, IME_START = 10, PREEDIT = 11, COMMIT = 12,
        CANCEL = 13, BLUR = 14, FOCUS = 15, PRESS = 16, SET_TEXT = 17, CONTEXT = 18,
        MULTI = 19, REDUCED = 20, ACCESS_FOCUS = 21, MAGNIFY = 22, PASTE = 23, COPY = 24, CUT = 25,
        PASTE_PIECE = 29;

    private static final Paint metrics = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    private static final Typeface[] faces = {
        Typeface.DEFAULT, Typeface.create(Typeface.DEFAULT, 500, false),
        Typeface.create(Typeface.DEFAULT, 600, false), Typeface.DEFAULT_BOLD
    };

    static void font(Paint p, float size, int weight) {
        p.setTypeface(faces[weight >= 700 ? 3 : weight >= 600 ? 2 : weight >= 500 ? 1 : 0]);
        p.setTextSize(size);
    }

    // Called synchronously from Rust, including while laying out the first frame.
    static float measure(byte[] bytes, float size, int weight) {
        font(metrics, size, weight);
        return metrics.measureText(new String(bytes, StandardCharsets.UTF_8));
    }
}
