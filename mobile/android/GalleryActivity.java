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
        remember();
        // What the new program asks for is not for the view of an activity that is about to go.
        Native.host = null;
        instance = Native.init(dark, !ValueAnimator.areAnimatorsEnabled(), route(getIntent()));
        // Android ends an app it needs the memory of. A person comes back to the page they left.
        byte[] open = saved == null ? null : saved.getByteArray("open");
        if (open != null) Native.event(Native.RESTORE, 0, 0, 0, 0, 0, open);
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
    }

    // Where `platform::saved` keeps things. It is said once, before Rust has threads that read it.
    private void remember() {
        String files = getFilesDir().getPath();
        if (files.equals(android.system.Os.getenv("HOME"))) return;
        try { android.system.Os.setenv("HOME", files, true); }
        catch (android.system.ErrnoException none) {
            android.util.Log.w("RustyGUI", "Settings are not remembered", none);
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

    // Where the application starts, such as the page of a link or of a notification.
    private static byte[] route(android.content.Intent intent) {
        String route = intent.getStringExtra("route");
        android.net.Uri link = intent.getData();
        if (route == null && link != null) route = link.toString().replaceFirst("^[^:]*:(//)?", "");
        return (route == null ? "" : route).getBytes(java.nio.charset.StandardCharsets.UTF_8);
    }

    // The app is open already.
    @Override protected void onNewIntent(android.content.Intent intent) {
        super.onNewIntent(intent);
        byte[] to = route(intent);
        if (to.length > 0) host.route(to);
    }

    @Override protected void onActivityResult(int request, int code, android.content.Intent data) {
        host.files.result(request, code, data);
    }

    /** A film takes the whole screen: 1 a wide one, 2 another, 0 when it is over. */
    void whole(int film) {
        // A small screen turns for a wide film, also while turning is switched off.
        boolean turns = film == 1 && getResources().getConfiguration().smallestScreenWidthDp < 600;
        setRequestedOrientation(turns ? android.content.pm.ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            : android.content.pm.ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
        View all = getWindow().getDecorView();
        if (Build.VERSION.SDK_INT >= 30) {
            android.view.WindowInsetsController bars = getWindow().getInsetsController();
            bars.setSystemBarsBehavior(android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            if (film != 0) bars.hide(WindowInsets.Type.systemBars()); else bars.show(WindowInsets.Type.systemBars());
        } else {
            int hidden = View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
            int now = all.getSystemUiVisibility();
            all.setSystemUiVisibility(film != 0 ? now | hidden : now & ~hidden);
        }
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
    @Override protected void onSaveInstanceState(Bundle to) {
        super.onSaveInstanceState(to);
        byte[] open = Native.save();
        if (open != null && open.length > 0) to.putByteArray("open", open);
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
        if (!host.back.go()) super.onBackPressed();
    }
}
