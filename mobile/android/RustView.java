package org.rustygui.gallery;

import android.animation.ValueAnimator;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.graphics.Canvas;
import android.view.*;
import android.view.accessibility.*;
import android.view.inputmethod.*;
import android.widget.OverScroller;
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
    private final OverScroller fling;
    private final GestureDetector detector;
    private final ScaleGestureDetector pinch;
    private final ViewConfiguration config;
    private final InputMethodManager ime;
    private float density, lastX, lastY;
    private boolean running, closed, scheduled, editing, scrolling, dragging, down, multi, pendingEdit, held, carried;
    private float startX, startY;
    private int button, lastScrollX, lastScrollY, background;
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
        fling = new OverScroller(context);
        tree = new SemanticTree(this);
        detector = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override public boolean onDown(MotionEvent e) { return true; }
            @Override public boolean onDoubleTap(MotionEvent e) { multi = true; return true; }
            @Override public void onLongPress(MotionEvent e) {
                if (down && !dragging) {
                    cancelPress();
                    // A widget may take the finger from here on. Otherwise this opens a menu.
                    held = send(HOLD, lastX, lastY, 0, 0, 0, null);
                    carried = false;
                }
            }
            @Override public boolean onScroll(MotionEvent start, MotionEvent now, float dx, float dy) {
                if (dragging || pinch.isInProgress() || (!down && !scrolling)) return false;
                if (!scrolling) {
                    cancelPress();
                    send(BEGIN, lastX, lastY, 0, 0, 0, null);
                    scrolling = true;
                }
                send(SCROLL, lastX, lastY, dx/density, dy/density, 0, null);
                return true;
            }
            @Override public boolean onFling(MotionEvent a, MotionEvent b, float vx, float vy) {
                if (!scrolling || !ValueAnimator.areAnimatorsEnabled()) return false;
                lastScrollX = lastScrollY = 0;
                fling.fling(0, 0, (int)-vx, (int)-vy,
                    Integer.MIN_VALUE, Integer.MAX_VALUE, Integer.MIN_VALUE, Integer.MAX_VALUE);
                postInvalidateOnAnimation();
                return true;
            }
        });
        pinch = new ScaleGestureDetector(context, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
            @Override public boolean onScale(ScaleGestureDetector d) {
                send(MAGNIFY, d.getFocusX()/density, d.getFocusY()/density, d.getScaleFactor()-1, 0, 0, null);
                return true;
            }
        });
        pinch.setQuickScaleEnabled(false);
    }

    void pause() {
        stopScroll();
        cancelPress();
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
            default: answer.give(false, "This app cannot do that.".getBytes(StandardCharsets.UTF_8));
        }
    }
    private void answer(int number, boolean done, byte[] data) {
        if (!closed) accept(Native.event(ANSWER, done ? 1 : 0, 0, number, 0, 0, data));
    }
    void resume() {
        running = true;
        send(REDUCED, 0, 0, ValueAnimator.areAnimatorsEnabled() ? 0 : 1, 0, 0, null);
        simple(FOCUS);
        invalidate();
    }

    void reconfigure() {
        density = getResources().getDisplayMetrics().density;
        if (getWidth() > 0 && getHeight() > 0 && !closed) {
            accept(Native.resize(getWidth()/density, getHeight()/density, density, true));
            invalidate();
        }
    }
    @Override protected void onSizeChanged(int w, int h, int oldw, int oldh) { reconfigure(); }

    // An armed caret wants time updates but only changes its pixels on a
    // blink. Separate animation callbacks from expensive scene presentation.
    private void schedule(int flags) {
        if (running && !closed && (flags & TICK) != 0) {
            if (!scheduled) {
                if (lastFrame == 0) lastFrame = System.nanoTime();
                Choreographer.getInstance().postFrameCallback(this);
                scheduled = true;
            }
        } else {
            if (scheduled) Choreographer.getInstance().removeFrameCallback(this);
            scheduled = false;
            lastFrame = 0;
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
        if ((flags & COPIED) != 0) publishCopy();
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
        int current = Native.editorId();
        if (focused != editing || current != session) {
            if (connection != null) connection.closeConnection();
            connection = null;
            session = current;
            editing = focused;
            ime.restartInput(this);
            if (editing) ime.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT);
            else ime.hideSoftInputFromWindow(getWindowToken(), 0);
        } else if (connection != null) {
            connection.synchronizeSelection(ime);
        }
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

    private void cancelPress() {
        if (down && !pendingEdit) send(UP, -1, -1, button, 0, 0, null);
        down = pendingEdit = false;
        if (held) send(UP, -1, -1, 0, 0, 0, null);
        held = false;
    }
    private void stopScroll() {
        fling.forceFinished(true);
        if (scrolling) send(END, lastX, lastY, 0, 0, 0, null);
        scrolling = false;
    }
    @Override public void computeScroll() {
        if (!running || !scrolling || fling.isFinished()) return;
        if (fling.computeScrollOffset()) {
            int x = fling.getCurrX(), y = fling.getCurrY();
            send(SCROLL, lastX, lastY, (x-lastScrollX)/density, (y-lastScrollY)/density, 0, null);
            lastScrollX = x;
            lastScrollY = y;
        }
        if (fling.isFinished()) stopScroll();
        else postInvalidateOnAnimation();
    }
    @Override public boolean onTouchEvent(MotionEvent e) {
        if (!running) return false;
        int action = e.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            stopScroll();
            requestFocus();
            String control = tree.control(e.getX(), e.getY());
            dragging = e.isFromSource(InputDevice.SOURCE_MOUSE) || control.equals("SeekBar");
            // A swipe starting over an input must not open the keyboard mid-scroll.
            pendingEdit = !dragging && control.equals("EditText");
            startX = e.getX()/density;
            startY = e.getY()/density;
            button = e.isButtonPressed(MotionEvent.BUTTON_SECONDARY) ? 2
                : e.isButtonPressed(MotionEvent.BUTTON_TERTIARY) ? 1 : 0;
        }
        lastX = e.getX()/density;
        lastY = e.getY()/density;
        pinch.onTouchEvent(e);
        detector.onTouchEvent(e);
        switch (action) {
            case MotionEvent.ACTION_DOWN:
                down = true;
                if (multi) pendingEdit = false;
                if (!pendingEdit) send(DOWN, lastX, lastY, button, 0, 0, null);
                if (multi) send(MULTI, lastX, lastY, button, 2, 0, null);
                multi = false;
                break;
            case MotionEvent.ACTION_POINTER_DOWN:
            case MotionEvent.ACTION_CANCEL:
                cancelPress();
                stopScroll();
                break;
            case MotionEvent.ACTION_MOVE:
                if (down && dragging) send(MOVE, lastX, lastY, 0, 0, 0, null);
                if (held && (carried || Math.hypot(lastX - startX, lastY - startY) >= 8)) {
                    carried = true;
                    send(MOVE, lastX, lastY, 0, 0, 0, null);
                }
                break;
            case MotionEvent.ACTION_UP:
                if (down && pendingEdit) {
                    send(DOWN, startX, startY, button, 0, 0, null);
                    if (editing) ime.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT);
                }
                if (down || (held && carried)) send(UP, lastX, lastY, button, 0, 0, null);
                held = false;
                if (!e.isFromSource(InputDevice.SOURCE_MOUSE)) send(MOVE, -1, -1, 0, 0, 0, null);
                down = pendingEdit = false;
                if (fling.isFinished()) stopScroll();
                break;
            default: break;
        }
        return true;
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
    private void publishCopy() {
        String copied = new String(Native.clipboard(), StandardCharsets.UTF_8);
        if (!copied.isEmpty()) getContext().getSystemService(ClipboardManager.class)
            .setPrimaryClip(ClipData.newPlainText(null, copied));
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
        if (!send(op, 0, 0, 0, 0, mods, null)) return false;
        publishCopy();
        return true;
    }
}
