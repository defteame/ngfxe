// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.Context;

/** The library's methods, and the three the library calls. src/java.rs is their other side: each is changed in both. */
final class Core {
  /**
   * Which core a page runs over: the library's, compiled natively, or the page's own module. Both are in the app, and
   * this is the one place that chooses.
   */
  static final boolean NATIVE = true;

  /** What the core of one page says, from the core's own threads. */
  interface Page {
    void onEvent(int page, String envelope);

    void onBytes(int page, byte[] message);

    /** A picture waits: picture(page) gives it. */
    void onPicture(int page);
  }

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
}
