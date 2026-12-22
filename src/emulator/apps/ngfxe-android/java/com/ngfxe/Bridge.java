// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.Context;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.webkit.WebView;
import androidx.webkit.JavaScriptReplyProxy;
import androidx.webkit.WebMessageCompat;
import androidx.webkit.WebViewCompat;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The port between one web view's page and the native core (docs/architecture/apps.md#the-android-app). The page's
 * side is `@ngfxe/host-web`'s android.ts: envelopes as text that starts with `{`, words between the two shells that
 * start with `!`, and bytes. It lives on the main thread; the core's threads only hand over.
 */
final class Bridge implements WebViewCompat.WebMessageListener, Core.Page {
  /** The port's name on the page. */
  static final String NAME = "ngfxeCore";

  /** How long the page has to say that it drew a picture before the next one goes all the same. */
  private static final long LATE_MS = 500;

  /** Starts cores, one after the other: a start waits for the core before it to end. */
  private static final ExecutorService STARTER =
      Executors.newSingleThreadExecutor(r -> new Thread(r, "ngfxe-start"));

  /** The last page's number, in the whole process. */
  private static int last;

  private final Context app;
  private final String image;
  private final boolean sound;

  // asynchronous: a picture does not wait for the window's next frame to be laid out
  private final Handler main = Handler.createAsync(Looper.getMainLooper());
  private final Runnable late = () -> give(Core.drawn(this.page, true));

  /** The page's number, from its `!start` on; a page loaded again has a new one. */
  private int page;

  private JavaScriptReplyProxy reply;

  Bridge(Context app, String image, boolean sound) {
    this.app = app;
    this.image = image;
    this.sound = sound;
  }

  @Override
  public void onPostMessage(
      WebView view, WebMessageCompat message, Uri origin, boolean mainFrame, JavaScriptReplyProxy proxy) {
    String m = mainFrame ? message.getData() : null;
    if (m == null) return;
    if (m.startsWith("{")) {
      Core.post(page, m);
    } else if (m.equals("!painted")) {
      main.removeCallbacks(late);
      give(Core.drawn(page, false));
    } else if (m.equals("!start")) {
      reply = proxy;
      start();
    }
  }

  private void start() {
    int mine = page = ++last;
    Core.shown = this;
    STARTER.execute(
        () -> {
          String why;
          Certificates.tell();
          try {
            why = Core.start(mine, app.getFilesDir().getPath(), Sounds.folder(app).getPath(), image, sound);
          } catch (IOException e) {
            why = "The built-in sounds could not be unpacked: " + e.getMessage();
          }
          if (why != null) Log.e(NgfxeApp.TAG, "no core: " + why);
          onEvent(mine, why == null ? "!started" : "!refused " + why);
        });
  }

  /** The page is gone: nothing more is said to it. Its core goes on until the next page's starts. */
  void close() {
    reply = null;
    main.removeCallbacksAndMessages(null);
    if (Core.shown == this) Core.shown = null;
  }

  @Override
  public void onEvent(int of, String text) {
    main.post(
        () -> {
          if (of == page && reply != null) reply.postMessage(text);
        });
  }

  @Override
  public void onBytes(int of, byte[] message) {
    main.post(
        () -> {
          if (of == page && reply != null) reply.postMessage(message);
        });
  }

  @Override
  public void onPicture(int of) {
    main.post(
        () -> {
          if (of == page) give(Core.picture(of));
        });
  }

  private void give(byte[] picture) {
    if (picture == null || reply == null) return;
    reply.postMessage(picture);
    main.removeCallbacks(late);
    main.postDelayed(late, LATE_MS);
  }
}
