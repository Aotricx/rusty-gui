package org.rustygui.gallery;

import android.animation.ValueAnimator;
import android.app.Activity;
import android.content.res.Configuration;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;

public final class GalleryActivity extends Activity {
    private RustView host;
    private SafeArea root;
    private int instance;

    // Paint only the system strips. Painting the whole window behind each
    // opaque scene needlessly doubles full-screen fill on every frame.
    private final class SafeArea extends FrameLayout {
        private final android.graphics.Paint bar = new android.graphics.Paint();
        SafeArea() {
            super(GalleryActivity.this);
            setWillNotDraw(false);
        }
        @Override protected void onDraw(android.graphics.Canvas canvas) {
            float w = getWidth(), h = getHeight();
            float top = getPaddingTop(), bottom = h - getPaddingBottom();
            canvas.drawRect(0, 0, w, top, bar);
            canvas.drawRect(0, bottom, w, h, bar);
            canvas.drawRect(0, top, getPaddingLeft(), bottom, bar);
            canvas.drawRect(w - getPaddingRight(), top, w, bottom, bar);
        }
    }

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            getWindow().setStatusBarColor(Color.TRANSPARENT);
            getWindow().setNavigationBarColor(Color.TRANSPARENT);
            getWindow().setNavigationBarContrastEnforced(false);
        }
        else getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
            == Configuration.UI_MODE_NIGHT_YES;
        instance = Native.init(dark, !ValueAnimator.areAnimatorsEnabled(), route(getIntent()));
        root = new SafeArea();
        getWindow().setBackgroundDrawable(null);
        // Films lie under the window. Choosing this later would make the first one flash.
        getWindow().setFormat(android.graphics.PixelFormat.TRANSLUCENT);
        host = new RustView(this);
        root.addView(host.films, new FrameLayout.LayoutParams(-1, -1));
        root.addView(host, new FrameLayout.LayoutParams(-1, -1));
        if (Build.VERSION.SDK_INT >= 30) {
            root.setOnApplyWindowInsetsListener((view, insets) -> {
                android.graphics.Insets edge = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                view.setPadding(edge.left, edge.top, edge.right, edge.bottom);
                return WindowInsets.CONSUMED;
            });
        }
        setContentView(root);
        host.requestFocus();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                () -> { if (!host.key(Native.KEY_DOWN, "Escape", 0)) finish(); });
        }
    }

    // Where the application starts, such as the page of a link.
    private static byte[] route(android.content.Intent intent) {
        String route = intent.getStringExtra("route");
        return (route == null ? "" : route).getBytes(java.nio.charset.StandardCharsets.UTF_8);
    }

    @Override protected void onActivityResult(int request, int code, android.content.Intent data) {
        host.files.result(request, code, data);
    }

    void colors(int background) {
        boolean light = Color.luminance(background) > .5;
        root.bar.setColor(background);
        root.invalidate();
        if (Build.VERSION.SDK_INT >= 30) {
            int mask = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            getWindow().getInsetsController().setSystemBarsAppearance(light ? mask : 0, mask);
        } else {
            getWindow().setStatusBarColor(background);
            getWindow().setNavigationBarColor(background);
            getWindow().getDecorView().setSystemUiVisibility(light ?
                (View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR) : 0);
        }
    }

    @Override public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        host.reconfigure();
    }
    @Override protected void onPause() { host.pause(); super.onPause(); }
    @Override protected void onResume() { super.onResume(); host.resume(); }
    // Split screen and a dialog of the system leave a film visible, so it stops only here.
    @Override protected void onStop() { host.films.hide(); super.onStop(); }
    @Override protected void onStart() { super.onStart(); host.films.show(); }
    @Override protected void onDestroy() {
        host.close();
        Native.destroy(instance);
        super.onDestroy();
    }

    @Override public void onBackPressed() {
        if (!host.key(Native.KEY_DOWN, "Escape", 0)) super.onBackPressed();
    }
}
