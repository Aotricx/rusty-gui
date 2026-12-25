package org.rustygui.gallery;

import android.annotation.TargetApi;
import android.app.Activity;
import android.os.Build;
import android.window.BackEvent;
import android.window.OnBackAnimationCallback;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/**
 * The back gesture. The app only listens while it has something to go back from, so that the system
 * can show the home screen behind it otherwise.
 */
final class Back {
    private static final int EVENT = 35, BEGAN = 0, MOVED = 1, CANCELLED = 2, DONE = 3;
    private final Activity activity;
    private final RustView view;
    private Object callback;

    Back(Activity activity, RustView view) {
        this.activity = activity;
        this.view = view;
    }

    private boolean send(int phase, float part) { return view.send(EVENT, 0, 0, phase, part, 0, null); }

    /** Goes back in the app. Returns false when there was nothing to leave. */
    boolean go() { return send(DONE, 0); }

    void possible(boolean possible) {
        if (Build.VERSION.SDK_INT < 33 || possible == (callback != null)) return;
        if (possible) listen(); else leave();
    }

    @TargetApi(33) private void listen() {
        OnBackInvokedCallback now = Build.VERSION.SDK_INT >= 34 ? new Gesture() : this::done;
        activity.getOnBackInvokedDispatcher()
            .registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, now);
        callback = now;
    }
    @TargetApi(33) private void leave() {
        activity.getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback((OnBackInvokedCallback)callback);
        callback = null;
    }
    private void done() { if (!go()) activity.finish(); }

    @TargetApi(34) private final class Gesture implements OnBackAnimationCallback {
        @Override public void onBackStarted(BackEvent event) { send(BEGAN, 0); }
        // The page gives way a little. How far the finger went is no promise yet.
        @Override public void onBackProgressed(BackEvent event) { send(MOVED, event.getProgress()*.3f); }
        @Override public void onBackCancelled() { send(CANCELLED, 0); }
        @Override public void onBackInvoked() { done(); }
    }
}
