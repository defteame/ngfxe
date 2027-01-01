// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.Handler;
import android.os.Looper;
import android.widget.FrameLayout;
import android.widget.ProgressBar;
import java.util.Locale;

/**
 * The person's files on their way into the app, for as long as that takes: how far it is, and a way to stop it. A copy
 * that is done at once shows nothing. Its methods may be called from any thread.
 */
final class CopyingDialog implements Copying.Seen {
  /** A copy done within this shows no window. */
  private static final long AFTER_MS = 500;

  /** The bar's parts. */
  private static final int PARTS = 1000;

  private final Activity window;
  private final Handler main = new Handler(Looper.getMainLooper());
  private final Runnable show = this::show;

  /** The copying itself, once it is known how much there is. */
  private volatile Copying job;

  private volatile boolean cancelled;

  // the main thread's, from here on
  private AlertDialog dialog;
  private ProgressBar bar;
  private long done;
  private long all;

  CopyingDialog(Activity window) {
    this.window = window;
    main.postDelayed(show, AFTER_MS);
  }

  /** What the person's Cancel stops from now on. */
  void stops(Copying copying) {
    job = copying;
    if (cancelled) copying.cancel();
  }

  /** The person stopped it, maybe before there was anything to copy. */
  boolean cancelled() {
    return cancelled;
  }

  @Override
  public void at(long done, long all) {
    main.post(
        () -> {
          this.done = done;
          this.all = all;
          draw();
        });
  }

  /** It is over, or its window goes. */
  void close() {
    main.post(
        () -> {
          main.removeCallbacks(show);
          if (dialog != null) dialog.dismiss();
          dialog = null;
        });
  }

  private void show() {
    if (window.isFinishing() || window.isDestroyed()) return;
    bar = new ProgressBar(window, null, android.R.attr.progressBarStyleHorizontal);
    bar.setMax(PARTS);
    FrameLayout room = new FrameLayout(window);
    int side = Math.round(24 * window.getResources().getDisplayMetrics().density);
    room.setPadding(side, side / 3, side, 0);
    room.addView(bar);
    dialog =
        new AlertDialog.Builder(window)
            .setTitle("Copying into ngfxe")
            .setMessage("")
            .setView(room)
            .setNegativeButton("Cancel", (d, which) -> cancel())
            .setCancelable(false)
            .create();
    draw();
    dialog.show();
  }

  private void cancel() {
    cancelled = true;
    Copying copying = job;
    if (copying != null) copying.cancel();
  }

  private void draw() {
    if (dialog == null) return;
    bar.setIndeterminate(all <= 0);
    if (all > 0) bar.setProgress((int) Math.min(PARTS, done * PARTS / all));
    dialog.setMessage(words(done, all));
  }

  /** How far it is, in words; `all` is 0 where nobody knows. */
  static String words(long done, long all) {
    if (done <= 0) return "Looking at the files…";
    return all > 0 ? megabytes(Math.min(done, all)) + " of " + megabytes(all) + " MB" : megabytes(done) + " MB";
  }

  private static String megabytes(long bytes) {
    return String.format(Locale.ROOT, "%.1f", bytes / 1e6);
  }
}
