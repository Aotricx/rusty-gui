package org.rustygui.gallery;

import android.animation.ValueAnimator;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.graphics.Canvas;
import android.view.*;
import android.view.accessibility.*;
import android.view.inputmethod.*;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import static org.rustygui.gallery.Native.*;

/** A single UI-thread Rust instance. Never polls when the scene is idle. */
final class RustView extends View implements Choreographer.FrameCallback {
    // Larger pastes cross into Rust in pieces and are refused above the Rust host's limit.
    private static final int PIECE = 1 << 20, PASTE_LIMIT = 16 << 20;
    private final GalleryActivity activity;
    private final Scene scene = new Scene();
    final Films films;
    final Files files;
    private final SemanticTree tree;
    private final Fingers fingers;
    final Back back;
    private final ViewConfiguration config;
    private final InputMethodManager ime;
    private float density;
    private boolean running, closed, scheduled, later, editing, keyboard;
    private int background, kind = -1;
    private long lastFrame;
    private int session;
    private EditorConnection connection;
    private boolean pendingInput, framed;
    private int flags;

    RustView(GalleryActivity context) {
        super(context);
        activity = context;
        Native.host = this;
        // Films change inside calls of Rust too, so it hears of it in the next turn.
        films = new Films(context, () -> post(() -> simple(WAKE)));
        files = new Files(context);
        density = getResources().getDisplayMetrics().density;
        setFocusableInTouchMode(true);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        config = ViewConfiguration.get(context);
        ime = context.getSystemService(InputMethodManager.class);
        tree = new SemanticTree(this);
        fingers = new Fingers(this);
        back = new Back(activity, this);
    }

    void pause() {
        touch(0, 5, 0, 0, 0);
        fingers.clear();
        running = false;
        if (connection != null) connection.closeConnection();
        connection = null;
        editing = false;
        simple(BLUR);
        schedule(0);
    }
    void close() {
        closed = true;
        films.clear();
        files.clear();
        scene.clear();
        if (Native.host == this) Native.host = null;
    }

    // The numbers are those of mobile/ABI.md.
    void asked(int number, int what, int id, double a, double b, byte[] data) {
        if (closed) return;
        String text = what == 5 ? "" : new String(data, StandardCharsets.UTF_8);
        Files.Answer answer = (done, bytes) -> { if (number != 0) answer(number, done, bytes); };
        switch (what) {
            case 1: files.choose(a != 0, text, answer); break;
            case 2: files.read(id, (long)a, (int)b, answer); break;
            case 3: files.forget(id); break;
            case 4: files.save(text, b != 0, answer); break;
            case 5: files.write(id, (long)a, data, answer); break;
            case 6: files.finish(id, b != 0, text, answer); break;
            case 7: files.discard(id); break;
            case 8: postDelayed(() -> answer.give(true, new byte[0]), (long)a); break;
            case 9:
                android.net.Uri uri = a != 0 ? files.uri((int)a) : text.startsWith("/")
                    ? android.net.Uri.fromFile(new java.io.File(text)) : android.net.Uri.parse(text);
                films.open(id, uri, why -> answer.give(why == null, (why == null ? "" : why).getBytes(StandardCharsets.UTF_8)));
                break;
            case 10: films.title(id, text); break;
            case 11: fingers.haptic(id); break;
            case 12: activity.open(text); break;
            case 13: activity.whole(id); break;
            default: answer.give(false, "This app cannot do that.".getBytes(StandardCharsets.UTF_8));
        }
    }
    private void answer(int number, boolean done, byte[] data) {
        if (!closed) accept(Native.event(ANSWER, done ? 1 : 0, 0, number, 0, 0, data));
    }
    void resume() {
        running = true;
        send(REDUCED, 0, 0, ValueAnimator.areAnimatorsEnabled() ? 0 : 1, 0, 0, null);
        // People choose this one in the settings, under touch and hold delay.
        Native.touch(0, 8, ViewConfiguration.getLongPressTimeout(), 0, 0);
        simple(FOCUS);
        invalidate();
    }

    /** The look the person chose for the phone. */
    void appear() {
        android.content.res.Configuration now = getResources().getConfiguration();
        boolean dark = (now.uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
            == android.content.res.Configuration.UI_MODE_NIGHT_YES;
        boolean contrast = android.provider.Settings.Secure.getInt(activity.getContentResolver(),
            "high_text_contrast_enabled", 0) != 0;
        if (android.os.Build.VERSION.SDK_INT >= 34)
            contrast |= getContext().getSystemService(android.app.UiModeManager.class).getContrast() >= .5f;
        send(APPEARANCE, contrast ? 1 : 0, 0, dark ? 1 : 0, now.fontScale, 0, null);
    }

    void reconfigure() {
        if (closed) return;
        size();
        appear();
    }
    private void size() {
        density = getResources().getDisplayMetrics().density;
        if (getWidth() > 0 && getHeight() > 0 && !closed) {
            accept(Native.resize(getWidth()/density, getHeight()/density, density, true));
            invalidate();
        }
    }
    @Override protected void onSizeChanged(int w, int h, int oldw, int oldh) { size(); }

    // An armed caret wants time updates but only changes its pixels on a
    // blink. Separate animation callbacks from expensive scene presentation.
    private void schedule(int flags) {
        Choreographer frames = Choreographer.getInstance();
        boolean tick = running && !closed && (flags & TICK) != 0, slow = (flags & SLOW) != 0;
        // While something only waits, the processor sleeps until the next look.
        if (scheduled && (!tick || later && !slow)) {
            frames.removeFrameCallback(this);
            scheduled = false;
            lastFrame = 0;
        }
        if (!tick) {
            lastFrame = 0;
        } else if (!scheduled) {
            if (lastFrame == 0) lastFrame = System.nanoTime();
            if (slow) frames.postFrameCallbackDelayed(this, 80);
            else frames.postFrameCallback(this);
            scheduled = true;
            later = slow;
        }
    }
    @Override public void doFrame(long nanos) {
        scheduled = false;
        if (!running || closed) return;
        float dt = Math.max(0, Math.min(100, (nanos - lastFrame) / 1_000_000f));
        lastFrame = nanos;
        send(TICK_EVENT, 0, 0, dt, 0, 0, null);
    }
    private boolean accept(int flags) {
        schedule(flags);
        // A press or key made a widget copy.
        if ((flags & COPIED) != 0) {
            String copied = sides.copied();
            if (!copied.isEmpty()) sides.write(copied);
        }
        if (running && (flags & DIRTY) != 0) {
            pendingInput = true;
            invalidate();
        }
        return (flags & HANDLED) != 0;
    }
    boolean send(int kind, float x, float y, float a, float b, int mods, String text) {
        if (closed) return false;
        byte[] bytes = text == null ? null : text.getBytes(StandardCharsets.UTF_8);
        if (kind == PASTE && bytes != null && bytes.length > PIECE) {
            if (bytes.length > PASTE_LIMIT) {
                android.widget.Toast.makeText(activity, "The paste is too large.",
                    android.widget.Toast.LENGTH_SHORT).show();
                return false;
            }
            int at = 0;
            for (; bytes.length - at > PIECE; at += PIECE)
                Native.event(PASTE_PIECE, 0, 0, 0, 0, 0, Arrays.copyOfRange(bytes, at, at + PIECE));
            bytes = Arrays.copyOfRange(bytes, at, bytes.length);
        }
        return accept(Native.event(kind, x, y, a, b, mods, bytes));
    }
    void route(byte[] to) { accept(Native.event(ROUTE, 0, 0, 0, 0, 0, to)); }
    boolean simple(int kind) { return send(kind, 0, 0, 0, 0, 0, null); }
    boolean key(int kind, String name, int mods) { return send(kind, 0, 0, 0, 0, mods, name); }
    boolean text(int kind, CharSequence text) { return key(kind, text.toString(), 0); }

    // Before anything is drawn, so that a film moves with its hole.
    @Override protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        getViewTreeObserver().addOnPreDrawListener(() -> {
            if (running && !closed && pendingInput) present();
            return true;
        });
    }
    private void present() {
        flags = Native.frame();
        framed = true;
        pendingInput = false;
        if (!films.isEmpty()) films.place(scene.holes(), density);
    }

    @Override protected void onDraw(Canvas canvas) {
        if (!running || closed) return;
        if (!framed) present();
        framed = false;
        int flags = this.flags;
        int color = scene.draw(canvas, density);
        if (color != background) { background = color; activity.colors(color); }
        schedule(flags);
        tree.frame(density);
        boolean focused = (flags & EDITING) != 0;
        int current = Native.editorId(), typed = Native.editorKind();
        if (focused != editing || current != session || typed != kind) {
            if (connection != null) connection.closeConnection();
            connection = null;
            session = current;
            kind = typed;
            editing = focused;
            ime.restartInput(this);
            if (editing) openKeyboard();
            else ime.hideSoftInputFromWindow(getWindowToken(), 0);
        } else if (connection != null) {
            connection.synchronizeSelection(ime);
        }
        if (editing && keyboard) openKeyboard();
        fingers.follow(density);
    }

    // Some keyboards query immediately after a commit, before the next draw.
    // Resolve pending input once, then let onDraw present the same scene.
    boolean current(EditorConnection candidate, int id) {
        if (!running || closed || !editing || connection != candidate) return false;
        if (pendingInput) {
            schedule(Native.frame());
            pendingInput = false;
        }
        return Native.editorId() == id;
    }

    // Phases 0 down, 1 moved, 2 up, 3 taken away. The others are in mobile/ABI.md.
    /** How hard a pen presses, or less than 0 for a finger. */
    void pen(float pressure) {
        if (!closed && running) Native.pen(pressure);
    }
    void touch(int finger, int phase, float x, float y, double time) {
        if (!closed && running) accept(Native.touch(finger, phase, x, y, time));
    }
    /** What the bars, the camera and the keyboard cover, in pixels. */
    void insets(int top, int right, int bottom, int left, int keyboard) {
        if (closed) return;
        accept(Native.insets(top/density, right/density, bottom/density, left/density, keyboard/density));
    }
    void wantKeyboard() {
        keyboard = true;
        if (editing && !pendingInput) openKeyboard();
    }
    private void openKeyboard() {
        keyboard = false;
        ime.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT);
    }
    @Override public boolean onTouchEvent(MotionEvent e) {
        if (!running) return false;
        if (e.getActionMasked() == MotionEvent.ACTION_DOWN) requestFocus();
        return fingers.event(e, density);
    }
    @Override public boolean onGenericMotionEvent(MotionEvent e) {
        if (e.getActionMasked() == MotionEvent.ACTION_SCROLL) {
            return send(SCROLL, e.getX()/density, e.getY()/density,
                e.getAxisValue(MotionEvent.AXIS_HSCROLL)*config.getScaledHorizontalScrollFactor()/density,
                -e.getAxisValue(MotionEvent.AXIS_VSCROLL)*config.getScaledVerticalScrollFactor()/density, 0, null);
        }
        return super.onGenericMotionEvent(e);
    }
    @Override public boolean dispatchHoverEvent(MotionEvent e) {
        if (tree.hover(e)) return true;
        if (e.getActionMasked() == MotionEvent.ACTION_HOVER_EXIT) send(MOVE, -1, -1, 0, 0, 0, null);
        else send(MOVE, e.getX()/density, e.getY()/density, 0, 0, 0, null);
        return super.dispatchHoverEvent(e);
    }
    @Override public AccessibilityNodeProvider getAccessibilityNodeProvider() { return tree; }
    @Override public boolean onCheckIsTextEditor() { return editing; }
    @Override public InputConnection onCreateInputConnection(EditorInfo out) {
        if (!editing || closed || !running) return null;
        if (connection != null) connection.closeConnection();
        connection = new EditorConnection(this, session);
        connection.configure(out);
        return connection;
    }
    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        return EditorConnection.handle(this, e) || super.dispatchKeyEvent(e);
    }
    private final Copying.Sides sides = new Copying.Sides() {
        @Override public boolean ask(boolean cut, int mods) { return send(cut ? CUT : COPY, 0, 0, 0, 0, mods, null); }
        @Override public boolean before() { return send(COPY, 0, 0, 1, 0, 0, null); }
        @Override public String copied() { return new String(Native.clipboard(), StandardCharsets.UTF_8); }
        @Override public boolean write(String words) {
            try {
                getContext().getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText(null, words));
                return true;
            } catch (RuntimeException error) {
                // The system takes about a megabyte.
                android.widget.Toast.makeText(activity, "This is too much to copy.",
                    android.widget.Toast.LENGTH_SHORT).show();
                return false;
            }
        }
    };
    boolean canPaste() {
        return getContext().getSystemService(ClipboardManager.class).hasPrimaryClip();
    }
    boolean clipboard(int op) { return clipboard(op, 0); }
    // Modifiers mark a typed Ctrl+C or Ctrl+X, which a terminal needs as a control byte.
    boolean clipboard(int op, int mods) {
        ClipboardManager cm = getContext().getSystemService(ClipboardManager.class);
        if (op == PASTE) {
            ClipData clip = cm.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) return false;
            CharSequence s = clip.getItemAt(0).coerceToText(activity);
            return s != null && text(PASTE, s);
        }
        return Copying.run(sides, op == CUT, mods);
    }
}
