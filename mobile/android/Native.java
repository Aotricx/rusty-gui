package org.rustygui.gallery;

import android.graphics.Paint;
import android.graphics.Typeface;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

final class Native {
    static { System.loadLibrary("portable"); }
    // init returns a token. destroy ignores one that a newer init has replaced.
    static native int init(boolean dark, boolean reduced, byte[] route);
    static native void woke();
    static native void destroy(int token);
    static native int resize(float width, float height, float density, boolean compact);
    static native int frame();
    static native int event(int kind, float x, float y, float a, float b, int mods, byte[] text);
    static native ByteBuffer commands();
    static native byte[] access();
    static native int revision();
    static native void pen(float pressure);
    static native int touch(int finger, int phase, float x, float y, double time);
    static native float touchInfo(int what);
    static native int insets(float top, float right, float bottom, float left, float keyboard);
    static native int editorId();
    static native int editorKind();
    static native int documentRevision();
    static native int selection(int edge);
    static native byte[] document();
    static native boolean upload(android.graphics.Bitmap target, int id, ByteBuffer data, int offset);
    static native byte[] clipboard();
    static native byte[] save();

    static final int HANDLED = 1, DIRTY = 2, TICK = 4, EDITING = 8, COPIED = 16, SLOW = 32;
    static final int TICK_EVENT = 0, MOVE = 1, DOWN = 2, UP = 3, SCROLL = 4, BEGIN = 5, END = 6,
        KEY_DOWN = 7, KEY_UP = 8, INPUT = 9, IME_START = 10, PREEDIT = 11, COMMIT = 12,
        CANCEL = 13, BLUR = 14, FOCUS = 15, PRESS = 16, SET_TEXT = 17, CONTEXT = 18,
        MULTI = 19, REDUCED = 20, ACCESS_FOCUS = 21, MAGNIFY = 22, PASTE = 23, COPY = 24, CUT = 25,
        WAKE = 28, PASTE_PIECE = 29, ANSWER = 30, APPEARANCE = 33, SELECT = 34, RESTORE = 36, ROUTE = 37;

    // One surface is live per UI thread. The newest one answers.
    static RustView host;
    private static final android.os.Handler ui = new android.os.Handler(android.os.Looper.getMainLooper());

    // From Rust, on the UI thread. It may not be entered again before this has returned.
    static void asked(int number, int what, int id, double a, double b, byte[] data) {
        // While the program is made there is no view yet. It is there when this runs.
        RustView then = host;
        ui.post(() -> {
            RustView view = then == null ? host : then;
            if (view != null) view.asked(number, what, id, a, b, data);
        });
    }
    static double played(int id, int what, double value) { return host == null ? 0 : host.films.act(id, what, value); }
    // From any thread.
    static void woken() {
        ui.post(() -> {
            woke();
            if (host != null) host.simple(WAKE);
        });
    }

    private static final Paint metrics = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    // Indexed by weight step 0..3, plus 4 for monospaced and 8 for italic.
    private static final Typeface[] faces = new Typeface[16];
    static {
        for (int i = 0; i < faces.length; i++) {
            Typeface family = (i & 4) != 0 ? Typeface.MONOSPACE : Typeface.DEFAULT;
            faces[i] = Typeface.create(family, 400 + 100 * (i & 3), (i & 8) != 0);
        }
    }

    // `face` is the weight, plus 1024 for monospaced and 2048 for italic text.
    static void font(Paint p, float size, int face) {
        int weight = face & 1023;
        int step = weight >= 700 ? 3 : weight >= 600 ? 2 : weight >= 500 ? 1 : 0;
        p.setTypeface(faces[step | ((face & 1024) != 0 ? 4 : 0) | ((face & 2048) != 0 ? 8 : 0)]);
        p.setTextSize(size);
    }

    // Called synchronously from Rust, including while laying out the first frame.
    static float measure(byte[] bytes, float size, int face) {
        font(metrics, size, face);
        return metrics.measureText(new String(bytes, StandardCharsets.UTF_8));
    }
}
