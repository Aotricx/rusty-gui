package org.rustygui.gallery;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.RectF;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.MediaPlayer;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.net.Uri;
import android.os.Build;
import android.os.PowerManager;
import android.util.SparseArray;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.widget.FrameLayout;
import java.io.IOException;
import java.util.function.Consumer;

/**
 * The films and sounds of one surface. Rust draws the controls and says where a picture belongs. The
 * picture itself is a surface under the scene, which has a hole there, so a film needs no frame of the
 * scene and no copy of its pixels.
 */
final class Films extends FrameLayout {
    private static final AudioAttributes FILM = new AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build();
    private final Activity activity;
    private final Runnable changed;
    private final AudioManager audio;
    private final AudioFocusRequest focus;
    private final SparseArray<Film> all = new SparseArray<>();
    private boolean focused, listening, hidden;
    /** What the lock screen and the headphones control: whatever was played last. */
    private Film current;
    private MediaSession session;

    Films(Activity activity, Runnable changed) {
        super(activity);
        this.activity = activity;
        this.changed = changed;
        audio = activity.getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(FILM)
            .setOnAudioFocusChangeListener(this::focusChanged).build();
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
    }

    /** {@code done} gets null when it is ready to play, or what went wrong in words for a person. */
    void open(int id, Uri uri, Consumer<String> done) {
        if (uri == null) { done.accept("The file is gone. Choose it again."); return; }
        Film film = new Film(uri, done);
        all.put(id, film);
        film.load();
    }
    boolean isEmpty() { return all.size() == 0; }
    void title(int id, String title) {
        Film film = all.get(id);
        if (film == null) return;
        film.title = title;
        publish();
    }

    /** The numbers are those of mobile/ABI.md. Runs inside Rust, so it calls nothing back. */
    double act(int id, int what, double value) {
        Film film = all.get(id);
        // A film that could not even begin to open has failed.
        if (film == null) return what == 10 ? 16 : 0;
        switch (what) {
            case 1: play(film); break;
            case 2: film.pause(); after(film); break;
            case 3: film.seek(Math.round(value * 1000)); after(film); break;
            case 4: film.volume((float)value); if (film.wanted) sound(film); break;
            case 5: film.rate((float)value); after(film); break;
            case 6: close(id); break;
            case 10: return film.flags();
            case 11: return film.at() / 1000.0;
            case 12: return film.length > 0 ? film.length / 1000.0 : -1;
            case 13: return film.width;
            case 14: return film.height;
            // Its picture moves on its own surface. The scene stays as it is.
            case 15: return 1;
            default: break;
        }
        return 0;
    }
    private void close(int id) {
        Film film = all.get(id);
        all.remove(id);
        film.close();
        if (film == current) current = null;
        after(film);
    }
    void clear() {
        while (all.size() > 0) close(all.keyAt(0));
        if (session != null) session.release();
        session = null;
    }

    /** Puts each picture where the frame that was just drawn has its hole. */
    void place(SparseArray<RectF> shown, float density) {
        for (int i = 0; i < all.size(); i++) {
            Film film = all.valueAt(i);
            if (film.picture == null) continue;
            RectF at = shown.get(all.keyAt(i));
            // Away from the screen it keeps its surface, and its picture is there at once.
            if (at == null) { film.picture.setTranslationX(-1e5f); continue; }
            int w = Math.round(at.width()*density), h = Math.round(at.height()*density);
            LayoutParams now = (LayoutParams)film.picture.getLayoutParams();
            if (now.width != w || now.height != h) {
                now.width = w;
                now.height = h;
                film.picture.setLayoutParams(now);
            }
            film.picture.setTranslationX(at.left*density);
            film.picture.setTranslationY(at.top*density);
        }
    }

    private void play(Film film) {
        current = film;
        sound(film);
        film.play();
        after(film);
    }
    /** A film without sound leaves the music of another app alone. */
    private void sound(Film film) {
        if (film.volume > 0 && !focused) {
            focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        }
        if (film.volume > 0 && !listening) {
            IntentFilter noisy = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
            activity.registerReceiver(unplugged, noisy);
            listening = true;
        }
    }
    /** Gives the sound back when nothing plays, and tells the system what there is to control. */
    private void after(Film film) {
        boolean loud = false;
        for (int i = 0; i < all.size(); i++) loud |= (all.valueAt(i).wanted || all.valueAt(i).held) && all.valueAt(i).volume > 0;
        if (!loud && focused) {
            audio.abandonAudioFocusRequest(focus);
            focused = false;
        }
        if (!loud && listening) {
            activity.unregisterReceiver(unplugged);
            listening = false;
        }
        publish();
    }
    // Headphones came out. Nobody wants the sound to go on through the speaker.
    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            for (int i = 0; i < all.size(); i++) if (all.valueAt(i).volume > 0) all.valueAt(i).pause();
            after(null);
            changed.run();
        }
    };
    private void focusChanged(int how) {
        for (int i = 0; i < all.size(); i++) {
            Film film = all.valueAt(i);
            if (how == AudioManager.AUDIOFOCUS_GAIN) {
                if (film.held) film.play();
            } else if (film.wanted && film.volume > 0 && how != AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) {
                film.pause();
                // A call or an alarm gives it back.
                film.held = how == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT;
            }
        }
        if (how == AudioManager.AUDIOFOCUS_LOSS) focused = false;
        after(null);
        changed.run();
    }

    /** A film waits for the person. Sound alone goes on, with a notification to stop it. */
    void hide() {
        hidden = true;
        for (int i = 0; i < all.size(); i++) if (all.valueAt(i).width > 0) all.valueAt(i).pause();
        after(null);
        changed.run();
    }
    void show() { hidden = false; }

    // Lock screen, headphones, watch and the notification.
    private void publish() {
        Film film = current;
        boolean shown = film != null && film.ready && film.volume > 0;
        if (!shown) {
            if (session != null) session.setActive(false);
            PlayerService.stop(activity);
            return;
        }
        if (session == null) {
            session = new MediaSession(activity, "films");
            session.setCallback(new MediaSession.Callback() {
                private void with(Consumer<Film> act) {
                    if (current == null) return;
                    act.accept(current);
                    changed.run();
                }
                @Override public void onPlay() { with(Films.this::play); }
                @Override public void onPause() { with(f -> { f.pause(); after(f); }); }
                @Override public void onStop() { onPause(); }
                @Override public void onSeekTo(long to) { with(f -> { f.seek(to); after(f); }); }
                @Override public void onFastForward() { hop(10_000); }
                @Override public void onRewind() { hop(-10_000); }
                private void hop(long by) {
                    with(f -> { f.seek(Math.max(0, Math.min(f.length > 0 ? f.length : Long.MAX_VALUE, f.at() + by))); after(f); });
                }
            });
        }
        session.setMetadata(new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, film.title)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, film.length > 0 ? film.length : -1).build());
        session.setPlaybackState(new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
                | PlaybackState.ACTION_SEEK_TO | PlaybackState.ACTION_FAST_FORWARD | PlaybackState.ACTION_REWIND)
            .setState(film.wanted ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, film.at(), film.rate).build());
        session.setActive(true);
        // A film stops when nobody sees it, so only sound needs a place in the notifications.
        if (film.width == 0) PlayerService.show(activity, session.getSessionToken(), film.title, film.wanted, hidden);
        else PlayerService.stop(activity);
    }

    private final class Film implements SurfaceHolder.Callback {
        final Uri uri;
        String title = "";
        /** Whether it should run. The player itself may still wait for data. */
        boolean wanted;
        /** A call stopped it. */
        boolean held;
        boolean ready;
        int width, height;
        long length = -1;
        float volume = 1, rate = 1;
        SurfaceView picture;
        private Consumer<String> done;
        private MediaPlayer player;
        private boolean failed, ended, waiting, seeking;
        /** Only the last of many wishes during a drag is worth a seek of its own. */
        private long target = -1;

        Film(Uri uri, Consumer<String> done) {
            this.uri = uri;
            this.done = done;
        }
        void load() {
            player = new MediaPlayer();
            player.setAudioAttributes(FILM);
            player.setWakeMode(activity, PowerManager.PARTIAL_WAKE_LOCK);
            player.setOnPreparedListener(p -> {
                ready = true;
                length = p.getDuration();
                sized(p.getVideoWidth(), p.getVideoHeight());
                player.setVolume(volume, volume);
                finish(null);
                if (target >= 0) chase();
                if (wanted) play();
                tell();
            });
            player.setOnVideoSizeChangedListener((p, w, h) -> { sized(w, h); tell(); });
            player.setOnCompletionListener(p -> {
                // A failed player says this too.
                if (failed) return;
                ended = true;
                wanted = false;
                tell();
            });
            player.setOnSeekCompleteListener(p -> {
                seeking = false;
                long reached = asked;
                if (target == reached) target = -1; else chase();
                tell();
            });
            player.setOnInfoListener((p, what, extra) -> {
                if (what == MediaPlayer.MEDIA_INFO_BUFFERING_START) waiting = true;
                else if (what == MediaPlayer.MEDIA_INFO_BUFFERING_END) waiting = false;
                else return false;
                tell();
                return true;
            });
            player.setOnErrorListener((p, what, extra) -> { fail(extra == MediaPlayer.MEDIA_ERROR_IO); return true; });
            try {
                player.setDataSource(activity, uri);
                player.prepareAsync();
            } catch (IOException | RuntimeException e) {
                // Rust still waits inside the request that opened it.
                post(() -> fail(false));
            }
        }
        private void fail(boolean lost) {
            failed = true;
            wanted = false;
            boolean away = uri.getScheme() != null && uri.getScheme().startsWith("http");
            finish(lost && away ? "The connection was lost." : "This device cannot play the file.");
            tell();
        }
        private void finish(String why) {
            if (done != null) done.accept(why);
            done = null;
        }
        private void tell() {
            if (player == null) return;
            if (picture != null) picture.setKeepScreenOn(wanted);
            after(this);
            changed.run();
        }
        private void sized(int w, int h) {
            width = w;
            height = h;
            if (w == 0 || picture != null) return;
            picture = new SurfaceView(activity);
            picture.getHolder().addCallback(this);
            picture.setTranslationX(-1e5f);
            addView(picture, new LayoutParams(w, h));
        }
        void play() {
            held = false;
            wanted = true;
            if (!ready || failed) return;
            if (ended) { ended = false; seek(0); }
            // A speed starts it as well.
            if (rate != 1) player.setPlaybackParams(player.getPlaybackParams().setSpeed(rate));
            else player.start();
            if (picture != null) picture.setKeepScreenOn(true);
        }
        void pause() {
            held = false;
            wanted = false;
            if (ready && !failed && player.isPlaying()) player.pause();
            if (picture != null) picture.setKeepScreenOn(false);
        }
        void rate(float value) {
            rate = value;
            if (ready && !failed && wanted) player.setPlaybackParams(player.getPlaybackParams().setSpeed(value));
        }
        void volume(float value) {
            volume = value;
            player.setVolume(value, value);
        }
        private long asked;
        void seek(long to) {
            ended = false;
            target = to;
            chase();
        }
        private void chase() {
            if (seeking || !ready || failed || target < 0) return;
            seeking = true;
            asked = target;
            player.seekTo(asked, MediaPlayer.SEEK_CLOSEST);
        }
        int flags() {
            if (failed) return 16;
            if (!ready) return 0;
            return 1 | (wanted ? 2 : 0) | (waiting || target >= 0 ? 4 : 0) | (ended ? 8 : 0);
        }
        long at() {
            if (target >= 0) return target;
            if (ended) return Math.max(0, length);
            return ready && !failed ? player.getCurrentPosition() : 0;
        }
        void close() {
            wanted = held = false;
            MediaPlayer old = player;
            player = null;
            old.release();
            if (picture != null) removeView(picture);
            finish("Stopped");
        }

        @Override public void surfaceCreated(SurfaceHolder holder) {
            if (player == null || failed) return;
            player.setDisplay(holder);
            // A new surface is empty until the next picture, and a film that stands has none.
            if (ready && !wanted) seek(at());
        }
        @Override public void surfaceChanged(SurfaceHolder holder, int format, int w, int h) {}
        @Override public void surfaceDestroyed(SurfaceHolder holder) {
            if (player != null) player.setDisplay(null);
        }
    }
}
