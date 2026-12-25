package org.rustygui.gallery;

import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.util.SparseArray;
import android.view.MotionEvent;
import android.view.accessibility.*;
import org.json.*;
import java.nio.charset.StandardCharsets;

import static android.view.accessibility.AccessibilityNodeInfo.*;
import static android.view.accessibility.AccessibilityEvent.*;

/** Exposes stable virtual children to TalkBack and UI Automator. */
final class SemanticTree extends AccessibilityNodeProvider {
    private final RustView view;
    private final AccessibilityManager manager;
    private final SparseArray<JSONObject> children = new SparseArray<>();
    private final int[] origin = new int[2];
    // Snapshot order is reading and paint order. Ids say nothing about either.
    private int[] order = new int[0];
    private SparseArray<String> said;
    private int revision;
    private float scale;
    private boolean stale;
    private int focus = HOST_VIEW_ID, hovered = HOST_VIEW_ID;

    SemanticTree(RustView view) {
        this.view = view;
        manager = view.getContext().getSystemService(AccessibilityManager.class);
    }

    void frame(float density) {
        int next = Native.revision();
        if (density != scale || revision != next) {
            scale = density;
            revision = next;
            stale = true;
        }
        if (manager.isEnabled() && refresh()) {
            AccessibilityEvent event = AccessibilityEvent.obtain(TYPE_WINDOW_CONTENT_CHANGED);
            event.setContentChangeTypes(CONTENT_CHANGE_TYPE_SUBTREE);
            event.setSource(view);
            view.sendAccessibilityEventUnchecked(event);
        }
    }

    private boolean refresh() {
        if (!stale) return false;
        stale = false;
        byte[] bytes = Native.access();
        children.clear();
        try {
            JSONArray data = new JSONArray(new String(bytes, StandardCharsets.UTF_8));
            order = new int[data.length()];
            for (int i = 0; i < data.length(); i++) {
                JSONObject n = data.getJSONObject(i);
                order[i] = n.getInt("id");
                children.put(order[i], n);
            }
        } catch (JSONException e) {
            throw new IllegalStateException("Invalid Rust accessibility snapshot", e);
        }
        if (children.get(focus) == null) focus = HOST_VIEW_ID;
        announce();
        return true;
    }

    // Says what changed by itself. What stands there from the start is no news.
    private void announce() {
        SparseArray<String> next = new SparseArray<>();
        for (int id : order) {
            JSONObject n = children.get(id);
            if (!n.has("live")) continue;
            String words = n.optString("news");
            next.put(id, words);
            if (said != null && !words.isEmpty() && !words.equals(said.get(id))) view.announceForAccessibility(words);
        }
        said = next;
    }

    private Rect bounds(JSONObject n) {
        double x = n.optDouble("x"), y = n.optDouble("y");
        return new Rect((int)(x*scale), (int)(y*scale),
            (int)Math.ceil((x+n.optDouble("w"))*scale), (int)Math.ceil((y+n.optDouble("h"))*scale));
    }
    private int hit(float x, float y) {
        refresh();
        for (int i = order.length-1; i >= 0; i--) {
            JSONObject n = children.get(order[i]);
            if (n.optBoolean("interactive") && bounds(n).contains((int)x,(int)y)) return order[i];
        }
        return HOST_VIEW_ID;
    }
    String control(float x, float y) {
        JSONObject n = children.get(hit(x, y));
        return n == null ? "" : widget(n.optString("role"));
    }
    boolean hover(MotionEvent event) {
        if (!manager.isTouchExplorationEnabled()) return false;
        int next = event.getActionMasked() == MotionEvent.ACTION_HOVER_EXIT
            ? HOST_VIEW_ID : hit(event.getX(), event.getY());
        if (next != hovered) {
            notify(hovered, TYPE_VIEW_HOVER_EXIT);
            hovered = next;
            notify(next, TYPE_VIEW_HOVER_ENTER);
        }
        return next != HOST_VIEW_ID;
    }

    private void notify(int id, int type) {
        if (id == HOST_VIEW_ID || !manager.isEnabled()) return;
        AccessibilityEvent event = AccessibilityEvent.obtain(type);
        event.setPackageName(view.getContext().getPackageName());
        event.setSource(view, id);
        view.getParent().requestSendAccessibilityEvent(view, event);
    }

    private static String widget(String role) {
        switch (role) {
            case "Button": case "Tab": return "Button";
            case "Slider": return "SeekBar";
            case "Switch": return "Switch";
            case "Checkbox": return "CheckBox";
            case "Radio": return "RadioButton";
            case "TextBox": case "MultilineTextBox": case "SearchBox": case "ComboBox": return "EditText";
            case "ProgressBar": return "ProgressBar";
            case "Image": return "ImageView";
            default: return "TextView";
        }
    }

    @Override public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
        refresh();
        if (id == HOST_VIEW_ID) {
            AccessibilityNodeInfo host = AccessibilityNodeInfo.obtain(view);
            view.onInitializeAccessibilityNodeInfo(host);
            host.setScrollable(true);
            host.addAction(ACTION_SCROLL_BACKWARD);
            host.addAction(ACTION_SCROLL_FORWARD);
            // Without what only holds or repeats something else, so that nothing is heard twice.
            for (int child : order)
                if (!children.get(child).optBoolean("hush")) host.addChild(view, child);
            return host;
        }
        JSONObject n = children.get(id);
        if (n == null) return null;
        AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
        info.setSource(view, id);
        info.setParent(view);
        info.setPackageName(view.getContext().getPackageName());
        info.setVisibleToUser(view.isShown());
        info.setEnabled(!n.optBoolean("disabled"));
        Rect box = bounds(n);
        info.setBoundsInParent(box);
        view.getLocationOnScreen(origin);
        box.offset(origin[0],origin[1]);
        info.setBoundsInScreen(box);
        String role = n.optString("role"), kind = widget(role);
        info.setClassName("android.widget." + kind);
        info.setHeading(role.startsWith("Heading"));
        info.setContentDescription(n.optString("label"));
        if (n.has("description")) info.setHintText(n.optString("description"));
        info.setText(n.optString("value"));
        info.setSelected(n.optBoolean("selected"));
        info.setCheckable(n.has("checked") || n.has("pressed"));
        info.setChecked(n.optBoolean("checked") || n.optBoolean("pressed"));
        if (Build.VERSION.SDK_INT >= 30
                && ("mixed".equals(n.optString("checked")) || "mixed".equals(n.optString("pressed"))))
            info.setStateDescription("Partially checked");
        if (n.has("max")) info.setRangeInfo(RangeInfo.obtain(RangeInfo.RANGE_TYPE_FLOAT,
            (float)n.optDouble("min"), (float)n.optDouble("max"), (float)n.optDouble("now")));
        info.setAccessibilityFocused(id == focus);
        info.addAction(id == focus ? ACTION_CLEAR_ACCESSIBILITY_FOCUS : ACTION_ACCESSIBILITY_FOCUS);
        if (n.optBoolean("interactive") && info.isEnabled()) {
            info.setFocusable(true);
            info.setFocused(n.optBoolean("focused"));
            info.setClickable(true);
            info.addAction(ACTION_FOCUS);
            info.addAction(ACTION_CLICK);
            if (kind.equals("EditText")) {
                info.setEditable(true);
                info.setMultiLine(role.equals("MultilineTextBox"));
                info.addAction(ACTION_SET_TEXT);
            }
            if (kind.equals("SeekBar")) {
                info.addAction(ACTION_SCROLL_FORWARD);
                info.addAction(ACTION_SCROLL_BACKWARD);
            }
        }
        return info;
    }

    @Override public AccessibilityNodeInfo findFocus(int type) {
        refresh();
        if (type == FOCUS_ACCESSIBILITY)
            return focus == HOST_VIEW_ID ? null : createAccessibilityNodeInfo(focus);
        for (int child : order) {
            if (children.get(child).optBoolean("focused")) return createAccessibilityNodeInfo(child);
        }
        return null;
    }

    @Override public boolean performAction(int id, int action, Bundle args) {
        refresh();
        if (id == HOST_VIEW_ID) {
            if (action == ACTION_SCROLL_FORWARD || action == ACTION_SCROLL_BACKWARD) {
                float y = view.getHeight()*.7f/scale;
                return view.send(Native.SCROLL, view.getWidth()*.5f/scale, y, 0,
                    action == ACTION_SCROLL_FORWARD ? y : -y, 0, null);
            }
            return view.performAccessibilityAction(action, args);
        }
        JSONObject n = children.get(id);
        if (n == null) return false;
        switch (action) {
            case ACTION_ACCESSIBILITY_FOCUS:
                notify(focus, TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                focus = id;
                notify(id, TYPE_VIEW_ACCESSIBILITY_FOCUSED);
                return true;
            case ACTION_CLEAR_ACCESSIBILITY_FOCUS:
                if (focus != id) return false;
                focus = HOST_VIEW_ID;
                notify(id, TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                return true;
            default: break;
        }
        if (n.optBoolean("disabled") || !n.optBoolean("interactive")) return false;
        switch (action) {
            case ACTION_FOCUS: return view.send(Native.ACCESS_FOCUS, 0, 0, id, 0, 0, null);
            case ACTION_CLICK:
                if (!view.send(Native.PRESS, 0, 0, id, 0, 0, null)) return false;
                notify(id, TYPE_VIEW_CLICKED);
                return true;
            case ACTION_SET_TEXT:
                CharSequence text = args == null ? null : args.getCharSequence(ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE);
                return view.send(Native.SET_TEXT, 0, 0, id, 0, 0, text == null ? "" : text.toString());
            case ACTION_SCROLL_FORWARD: case ACTION_SCROLL_BACKWARD:
                return view.send(action == ACTION_SCROLL_FORWARD ? 26 : 27, 0, 0, id, 0, 0, null);
            default: return false;
        }
    }
}
