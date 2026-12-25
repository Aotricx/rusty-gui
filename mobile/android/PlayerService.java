package org.rustygui.gallery;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.media.session.MediaSession;
import android.os.IBinder;

/** Keeps sound alive behind a locked screen, and shows what plays with the controls of the system. */
public final class PlayerService extends Service {
    private static final int ID = 1;
    private static boolean running;
    private static MediaSession.Token token;
    private static String title;
    private static boolean playing;

    static void show(Activity activity, MediaSession.Token session, String name, boolean plays, boolean hidden) {
        boolean same = running && plays == playing && name.equals(title);
        token = session;
        title = name;
        playing = plays;
        // A sound that stands still does not need to begin one, and nothing may begin one from behind.
        if (same || !running && (!plays || hidden)) return;
        activity.startForegroundService(new Intent(activity, PlayerService.class));
        running = true;
    }
    static void stop(Context context) {
        if (running) context.stopService(new Intent(context, PlayerService.class));
        running = false;
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        NotificationManager all = getSystemService(NotificationManager.class);
        all.createNotificationChannel(new NotificationChannel("player", "Playing", NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, GalleryActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE);
        Notification note = new Notification.Builder(this, "player").setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(title).setContentIntent(open).setOngoing(playing)
            .setStyle(new Notification.MediaStyle().setMediaSession(token)).build();
        startForeground(ID, note);
        // Without this the person could not wipe away what they stopped.
        if (!playing) stopForeground(STOP_FOREGROUND_DETACH);
        return START_NOT_STICKY;
    }
    @Override public void onTaskRemoved(Intent intent) { stopSelf(); }
    @Override public void onDestroy() {
        running = false;
        getSystemService(NotificationManager.class).cancel(ID);
    }
    @Override public IBinder onBind(Intent intent) { return null; }
}
