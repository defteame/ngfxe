// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.content.res.Resources;
import android.graphics.drawable.Icon;
import android.os.Build;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.util.Log;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Flash images being made from the person's firmware files. The core makes them, on threads of its own and in the
 * process, not in a page or here. Some take many minutes, and Android stops an app that is out of sight: this service
 * says that there is work the person waits for, and shows how it stands, with a way to stop it. Without a right to show
 * it, or where Android refuses the service, the image is made all the same while the app is in sight.
 *
 * <p>All of it is the main thread's, {@link #makes} apart.
 */
public final class Making extends Service {
  private static final String CHANNEL = "making";
  private static final String CANCEL = "com.ngfxe.CANCEL_MAKING";

  /** The right to show a notice: Android has it from version 13 on, and before that every app may. */
  private static final String NOTICES = "android.permission.POST_NOTIFICATIONS";

  /** How the images stand, while any is made. */
  private static final int STANDS = 1;

  /** What became of one, where the app was out of sight. */
  private static final int ENDED = 2;

  /** The processor stays awake no longer than this after the core last said how far it is. */
  private static final long AWAKE_MS = 10 * 60_000;

  /** Android takes a few changes of a notice a second and drops more. */
  private static final long SAY_MS = 1000;

  private static final Handler MAIN = new Handler(Looper.getMainLooper());

  /** How an image stands. */
  private static final class Stage {
    final String words;
    final int done;
    final int of;

    Stage(String words, int done, int of) {
      this.words = words;
      this.done = done;
      this.of = of;
    }
  }

  /** The images being made, by name. */
  private static final Map<String, Stage> images = new LinkedHashMap<>();

  /** The service, while it runs. */
  private static Making running;

  private static PowerManager.WakeLock awake;
  private static boolean inSight;
  private static long said;

  /** What the core says of the images it makes. */
  static Core.Makes makes(Context app) {
    return new Core.Makes() {
      @Override
      public void making(String image, String stage, int done, int of) {
        MAIN.post(() -> stands(app, image, new Stage(stage, done, of)));
      }

      @Override
      public void made(String image, String how) {
        MAIN.post(() -> ended(app, image, how));
      }
    };
  }

  /** The app is in sight or not: in sight the page itself says what became of an image. */
  static void inSight(Context app, boolean is) {
    inSight = is;
    if (!is) return;
    notices(app).cancel(ENDED);
    // refused while the app was out of sight
    if (!images.isEmpty() && running == null) begin(app);
  }

  private static void stands(Context app, String image, Stage stage) {
    boolean first = images.isEmpty();
    Stage was = images.put(image, stage);
    awake(app);
    if (first) begin(app);
    boolean other = was == null || !was.words.equals(stage.words);
    long now = System.nanoTime() / 1_000_000;
    if (running == null || (!other && now - said < SAY_MS)) return;
    said = now;
    notices(app).notify(STANDS, notice(app));
  }

  private static void ended(Context app, String image, String how) {
    images.remove(image);
    if (images.isEmpty()) {
      if (awake != null && awake.isHeld()) awake.release();
      if (running != null) running.end();
    } else if (running != null) {
      notices(app).notify(STANDS, notice(app));
    }
    // stopped by the person: they know
    if (how.isEmpty() || inSight) return;
    if (how.charAt(0) == '+') say(app, "Flash image ready", image);
    else say(app, "Flash image not made", image + ": " + how.substring(1));
  }

  /** What became of an image, for a person who is elsewhere. */
  private static void say(Context app, String title, String words) {
    channel(app);
    Notification.Builder n = plain(app, title).setContentText(words).setAutoCancel(true);
    notices(app).notify(ENDED, n.setStyle(new Notification.BigTextStyle().bigText(words)).build());
  }

  private static void awake(Context app) {
    if (awake == null) {
      awake = app.getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ngfxe:making");
      awake.setReferenceCounted(false);
    }
    awake.acquire(AWAKE_MS);
  }

  private static void begin(Context app) {
    try {
      app.startForegroundService(new Intent(app, Making.class));
    } catch (RuntimeException e) {
      // out of sight already, or its time for the day is over
      Log.w(NgfxeApp.TAG, "no service for the image being made: " + e.getClass().getSimpleName());
    }
    SharedPreferences asked = app.getSharedPreferences("asked", MODE_PRIVATE);
    if (Build.VERSION.SDK_INT < 33 || asked.getBoolean(NOTICES, false) || Rights.given(app, NOTICES)) return;
    asked.edit().putBoolean(NOTICES, true).apply();
    Rights.ask(
        NOTICES,
        given -> {
          if (given && running != null) notices(app).notify(STANDS, notice(app));
        });
  }

  @Override
  public int onStartCommand(Intent intent, int flags, int id) {
    running = this;
    try {
      // always, and first: Android ends an app whose service it was told to wait for and that never comes
      startForeground(STANDS, notice(this), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
    } catch (RuntimeException e) {
      Log.w(NgfxeApp.TAG, "the service stays out of sight: " + e.getClass().getSimpleName());
    }
    if (intent != null && CANCEL.equals(intent.getAction())) Core.cancelMaking();
    if (images.isEmpty()) end();
    return START_NOT_STICKY;
  }

  /** Android 15 and later: out of sight this long is enough for a day, and the service must end at once. */
  public void onTimeout(int id, int type) {
    String image = String.join(", ", images.keySet());
    Core.cancelMaking();
    end();
    say(this, "Flash image not made", image + ": Android stops such work after some hours a day. Build it again with "
        + "ngfxe open.");
  }

  private void end() {
    running = null;
    stopForeground(STOP_FOREGROUND_REMOVE);
    stopSelf();
  }

  @Override
  public void onDestroy() {
    super.onDestroy();
    if (running == this) running = null;
  }

  @Override
  public IBinder onBind(Intent intent) {
    return null;
  }

  private static NotificationManager notices(Context app) {
    return app.getSystemService(NotificationManager.class);
  }

  /** The app's one kind of notice: no sound, no vibration, no mark on the app's icon. */
  private static void channel(Context app) {
    NotificationChannel c = new NotificationChannel(CHANNEL, "Flash images", NotificationManager.IMPORTANCE_LOW);
    c.setDescription("A flash image being made from firmware files");
    c.enableVibration(false);
    c.setSound(null, null);
    c.setShowBadge(false);
    notices(app).createNotificationChannel(c);
  }

  private static Notification.Builder plain(Context app, String title) {
    Intent open =
        new Intent(app, MainActivity.class).setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
    // the resources keep their own package's name, whatever the built app's is
    Resources all = app.getResources();
    int icon = all.getIdentifier("notice", "drawable", all.getResourcePackageName(app.getApplicationInfo().icon));
    return new Notification.Builder(app, CHANNEL)
        .setSmallIcon(icon)
        .setContentTitle(title)
        .setContentIntent(PendingIntent.getActivity(app, 0, open, PendingIntent.FLAG_IMMUTABLE));
  }

  /** How the images stand: the one begun first, and how many more. */
  private static Notification notice(Context app) {
    channel(app);
    String title = "Making a flash image";
    Stage stage = new Stage("", 0, 0);
    if (!images.isEmpty()) {
      Map.Entry<String, Stage> one = images.entrySet().iterator().next();
      stage = one.getValue();
      title = "Making the " + one.getKey() + (images.size() > 1 ? " and " + (images.size() - 1) + " more" : "");
    }
    String words = stage.words;
    if (!words.isEmpty()) words = words.substring(0, 1).toUpperCase(Locale.ROOT) + words.substring(1);
    Intent cancel = new Intent(app, Making.class).setAction(CANCEL);
    Notification.Action stop =
        new Notification.Action.Builder(
                (Icon) null, "Cancel", PendingIntent.getService(app, 0, cancel, PendingIntent.FLAG_IMMUTABLE))
            .build();
    return plain(app, title)
        .setContentText(words)
        .setProgress(stage.of, stage.done, stage.of == 0)
        .setCategory(Notification.CATEGORY_PROGRESS)
        .setOnlyAlertOnce(true)
        .setOngoing(true)
        .addAction(stop)
        .build();
  }
}
