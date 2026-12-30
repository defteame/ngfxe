// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.Context;
import android.util.Log;
import java.io.IOException;

/** The library's methods, and those the library calls. src/java.rs is their other side: each is changed in both. */
final class Core {
  /** What the core of one page says, from the core's own threads. */
  interface Page {
    void onEvent(int page, String envelope);

    void onBytes(int page, byte[] message);

    /** A picture waits: picture(page) gives it. */
    void onPicture(int page);
  }

  /** What the core asks of the person's files, from threads of its own that may wait. */
  interface Files {
    /** Shows a picker; answered(id, ...) follows, whatever becomes of it. */
    void ask(int id, String what, String name);

    /** Takes what the core wrote to where the person said: where that is, in their words. */
    String written(String path) throws IOException;
  }

  /** What the library says of newer versions, from any thread. */
  interface Updates {
    /** How they stand, for the page. */
    void onUpdate(String status);

    /** Opens an address in the person's browser: whether one did. */
    boolean browse(String url);
  }

  static volatile Updates updates;

  /** The app's pickers. */
  static volatile Files files;

  /** The page shown now; what comes for an earlier one is dropped by its number. */
  static volatile Page shown;

  private Core() {}

  /** Loads the library, once for the process, before all else here. Throws a LinkageError where the device cannot. */
  static void load(Context app) {
    System.loadLibrary("ngfxe_android");
    init(app);
  }

  private static native void init(Context app);

  /** What Android trusts servers by, for the cores started from now on: certificates as Certificates packs them, or
   * null and why there are none. */
  static native void trust(byte[] certificates, String why);

  /** Starts a core for a page, after the earlier page's has ended with its phone kept: null, or why it did not start.
   * It takes as long as that: never on the main thread. `image`: one listed at the start, or empty. */
  static native String start(int page, String files, String sounds, String image, boolean sound);

  static native void post(int page, String envelope);

  /** The newest picture, where the page has drawn the one before; else null. */
  static native byte[] picture(int page);

  /** The page drew its picture, or (late) has not said so for long: the next one that waits, or null. */
  static native byte[] drawn(int page, boolean late);

  /** The answer to a question of the core's (Files.ask): the paths, a line each, or empty where nothing was picked. */
  static native void answered(int id, String paths);

  /** What the page asks of the updates, or empty for how they stand: `+` and how they stand after it, or `-` and why
   * not. */
  static native String updates(String ask);

  /** Whether the Nokia made a sound just now, heard or hushed. */
  static native boolean sounding();

  /** The Nokia goes on but is not heard, or is heard again; for the next page's core too. */
  static native void hush(boolean on);

  /** The app is out of sight: whether the phone's state and moment are on the disk within the limit. */
  static native boolean leave(int limitMs);

  static native void back();

  static native void stop();

  // called by the library

  private static void onEvent(int page, String envelope) {
    Page p = shown;
    if (p != null) p.onEvent(page, envelope);
  }

  private static void onBytes(int page, byte[] message) {
    Page p = shown;
    if (p != null) p.onBytes(page, message);
  }

  private static void onPicture(int page) {
    Page p = shown;
    if (p != null) p.onPicture(page);
  }

  private static void onAsk(int id, String what, String name) {
    Files f = files;
    if (f != null) f.ask(id, what, name);
    else answered(id, "");
  }

  private static void onUpdate(String status) {
    Updates u = updates;
    if (u != null) u.onUpdate(status);
  }

  private static boolean onBrowse(String url) {
    Updates u = updates;
    return u != null && u.browse(url);
  }

  /** `+` and where the file is now, or `-` and why it is not there. */
  private static String onWritten(String path) {
    Files f = files;
    if (f == null) return "-ngfxe has no window";
    try {
      return "+" + f.written(path);
    } catch (IOException | RuntimeException e) {
      Log.w(NgfxeApp.TAG, "not written for the person: " + e.getClass().getSimpleName());
      return "-" + (e.getMessage() == null ? "Android did not take the file" : e.getMessage());
    }
  }
}
