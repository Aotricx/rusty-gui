package org.rustygui.gallery;

import android.graphics.Rect;
import android.os.Build;
import android.view.*;
import android.widget.Magnifier;
import java.util.Collections;

import static org.rustygui.gallery.Native.*;

/**
 * Fingers go to Rust as they are, which knows what is under them. It answers what the system draws for
 * it: the menu for selected text, the magnifier and the taps of the device.
 */
final class Fingers {
    private final RustView view;
    private ActionMode menu;
    private Magnifier glass;
    private final Rect place = new Rect();
    private int state;
    private boolean closing;
    // Of a mouse.
    private int clicks, button;
    private long lastClick;
    private float lastX, lastY;

    Fingers(RustView view) { this.view = view; }

    boolean event(MotionEvent e, float density) {
        // Two fingers on a trackpad scroll as on the screen.
        boolean swipe = Build.VERSION.SDK_INT >= 34
            && e.getClassification() == MotionEvent.CLASSIFICATION_TWO_FINGER_SWIPE;
        if (e.isFromSource(InputDevice.SOURCE_MOUSE) && !swipe) return mouse(e, density);
        int action = e.getActionMasked(), one = e.getActionIndex();
        switch (action) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN: pass(e, one, 0, density); break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP:
                pass(e, one, 2, density);
                // Only a tap on text asks for the keyboard. Scrolling must not bring it back.
                if (((int)Native.touchInfo(0) & 16) != 0) view.wantKeyboard();
                break;
            case MotionEvent.ACTION_MOVE:
                for (int i = 0; i < e.getPointerCount(); i++) pass(e, i, 1, density);
                break;
            case MotionEvent.ACTION_CANCEL:
                for (int i = 0; i < e.getPointerCount(); i++) pass(e, i, 3, density);
                break;
            default: break;
        }
        return true;
    }
    private void pass(MotionEvent e, int i, int phase, float density) {
        view.pen(e.getToolType(i) == MotionEvent.TOOL_TYPE_STYLUS ? e.getPressure(i) : -1);
        view.touch(e.getPointerId(i) + 1, phase, e.getX(i)/density, e.getY(i)/density, e.getEventTime());
    }

    // A mouse works as on a computer.
    private boolean mouse(MotionEvent e, float density) {
        float x = e.getX()/density, y = e.getY()/density;
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                button = e.isButtonPressed(MotionEvent.BUTTON_SECONDARY) ? 2
                    : e.isButtonPressed(MotionEvent.BUTTON_TERTIARY) ? 1 : 0;
                boolean again = e.getEventTime() - lastClick < ViewConfiguration.getDoubleTapTimeout()
                    && Math.hypot(x - lastX, y - lastY) < 6;
                clicks = again ? clicks + 1 : 1;
                lastClick = e.getEventTime();
                lastX = x;
                lastY = y;
                view.send(DOWN, x, y, button, 0, 0, null);
                if (clicks > 1) view.send(MULTI, x, y, button, clicks, 0, null);
                break;
            case MotionEvent.ACTION_MOVE: view.send(MOVE, x, y, 0, 0, 0, null); break;
            case MotionEvent.ACTION_UP: view.send(UP, x, y, button, 0, 0, null); break;
            case MotionEvent.ACTION_CANCEL: view.send(UP, -1, -1, button, 0, 0, null); break;
            default: break;
        }
        return true;
    }

    /** After every frame: the menu and the magnifier follow what Rust says. */
    void follow(float density) {
        int now = (int)Native.touchInfo(0);
        float x = Native.touchInfo(1), y = Native.touchInfo(2);
        Rect rect = new Rect((int)(x*density), (int)(y*density), (int)((x + Native.touchInfo(3))*density),
            (int)((y + Native.touchInfo(4))*density));
        boolean wanted = (now & 1) != 0, moved = !rect.equals(place);
        place.set(rect);
        if (wanted && menu == null) {
            menu = view.startActionMode(new Menu(), ActionMode.TYPE_FLOATING);
        } else if (!wanted && menu != null) {
            closing = true;
            menu.finish();
            closing = false;
        } else if (wanted) {
            if (((now ^ state) & 12) != 0) menu.invalidate();
            if (moved) menu.invalidateContentRect();
        }
        if (Build.VERSION.SDK_INT >= 29 && moved) {
            // At the edge of the screen a handle would otherwise be the gesture for back.
            boolean handles = (now & 8) != 0 && rect.height() < 180*density;
            int reach = (int)(24*density);
            view.setSystemGestureExclusionRects(!handles ? Collections.emptyList()
                : Collections.singletonList(new Rect(0, rect.top - reach, view.getWidth(), rect.bottom + reach)));
        }
        view.back.possible((now & 32) != 0);
        state = now;
        if ((now & 2) != 0) {
            if (glass == null) glass = Build.VERSION.SDK_INT >= 29 ? new Magnifier.Builder(view).build() : new Magnifier(view);
            glass.show(Native.touchInfo(5)*density, Native.touchInfo(6)*density);
        } else if (glass != null) {
            glass.dismiss();
            glass = null;
        }
    }
    void clear() {
        if (menu != null) menu.finish();
        if (glass != null) glass.dismiss();
        glass = null;
    }

    void haptic(int kind) {
        int newer = Build.VERSION.SDK_INT >= 30 ? HapticFeedbackConstants.REJECT : HapticFeedbackConstants.LONG_PRESS;
        view.performHapticFeedback(kind == 0 ? HapticFeedbackConstants.TEXT_HANDLE_MOVE
            : kind == 1 ? HapticFeedbackConstants.LONG_PRESS
            : kind == 2 && Build.VERSION.SDK_INT >= 30 ? HapticFeedbackConstants.CONFIRM : newer);
    }

    private final class Menu extends ActionMode.Callback2 {
        @Override public boolean onCreateActionMode(ActionMode mode, android.view.Menu items) { return true; }
        @Override public boolean onPrepareActionMode(ActionMode mode, android.view.Menu items) {
            int now = (int)Native.touchInfo(0);
            boolean typed = (now & 4) != 0, selected = (now & 8) != 0;
            items.clear();
            if (typed && selected) item(items, android.R.id.cut, android.R.string.cut);
            if (selected) item(items, android.R.id.copy, android.R.string.copy);
            if (typed && view.canPaste()) item(items, android.R.id.paste, android.R.string.paste);
            item(items, android.R.id.selectAll, android.R.string.selectAll);
            return true;
        }
        private void item(android.view.Menu items, int id, int title) {
            items.add(android.view.Menu.NONE, id, items.size(), title)
                .setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS);
        }
        @Override public boolean onActionItemClicked(ActionMode mode, MenuItem item) {
            int id = item.getItemId();
            if (id == android.R.id.selectAll) {
                view.key(KEY_DOWN, "a", 2);
                view.key(KEY_UP, "a", 2);
                view.touch(0, 6, 0, 0, 0);
                return true;
            }
            view.clipboard(id == android.R.id.cut ? CUT : id == android.R.id.copy ? COPY : PASTE);
            mode.finish();
            return true;
        }
        @Override public void onDestroyActionMode(ActionMode mode) {
            menu = null;
            if (!closing) view.touch(0, 4, 0, 0, 0);
        }
        @Override public void onGetContentRect(ActionMode mode, View host, Rect out) {
            out.set(place);
            // Clear of the handles.
            if ((state & 8) != 0) out.bottom += (int)(24*host.getResources().getDisplayMetrics().density);
        }
    }
}
