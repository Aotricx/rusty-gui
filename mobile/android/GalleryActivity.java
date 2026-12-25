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
    private FrameLayout root;
    private int instance;
    private boolean moving;

    @Override protected void onCreate(Bundle saved) {
        dress();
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
        root = new FrameLayout(this);
        getWindow().setBackgroundDrawable(null);
        // Films lie under the window. Choosing this later would make the first one flash.
        getWindow().setFormat(android.graphics.PixelFormat.TRANSLUCENT);
        host = new RustView(this);
        root.addView(host.films, new FrameLayout.LayoutParams(-1, -1));
        root.addView(host, new FrameLayout.LayoutParams(-1, -1));
        if (Build.VERSION.SDK_INT >= 30) {
            // Rust draws under the bars and hears how far they and the keyboard reach in.
            root.setOnApplyWindowInsetsListener((view, insets) -> {
                if (!moving) surround(insets);
                return WindowInsets.CONSUMED;
            });
            root.setWindowInsetsAnimationCallback(new Slide());
        }
        setContentView(root);
        host.requestFocus();
        host.appear();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                () -> { if (!host.key(Native.KEY_DOWN, "Escape", 0)) finish(); });
        }
    }

    // The page moves with the keyboard, frame by frame.
    @android.annotation.TargetApi(30)
    private final class Slide extends android.view.WindowInsetsAnimation.Callback {
        Slide() { super(DISPATCH_MODE_STOP); }
        private boolean keyboard(android.view.WindowInsetsAnimation of) {
            return (of.getTypeMask() & WindowInsets.Type.ime()) != 0;
        }
        @Override public void onPrepare(android.view.WindowInsetsAnimation of) { moving |= keyboard(of); }
        @Override public WindowInsets onProgress(WindowInsets insets, java.util.List<android.view.WindowInsetsAnimation> all) {
            if (moving) surround(insets);
            return insets;
        }
        @Override public void onEnd(android.view.WindowInsetsAnimation of) {
            if (!keyboard(of)) return;
            moving = false;
            WindowInsets now = root.getRootWindowInsets();
            if (now != null) surround(now);
        }
    }
    @android.annotation.TargetApi(30)
    private void surround(WindowInsets insets) {
        android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
        int keyboard = insets.getInsets(WindowInsets.Type.ime()).bottom;
        host.insets(bars.top, bars.right, bars.bottom, bars.left, keyboard > bars.bottom ? keyboard : 0);
    }

    // The menus of the system follow the theme of the activity.
    private void dress() {
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
            == Configuration.UI_MODE_NIGHT_YES;
        setTheme(dark ? android.R.style.Theme_Material_NoActionBar : android.R.style.Theme_Material_Light_NoActionBar);
    }

    /** An address Rust has checked, which is a web page, a mail address or a phone number. */
    void open(String address) {
        android.content.Intent to = new android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(address));
        try { startActivity(to); }
        catch (android.content.ActivityNotFoundException none) {
            android.widget.Toast.makeText(this, "No app opens this address.", android.widget.Toast.LENGTH_SHORT).show();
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
        dress();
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
