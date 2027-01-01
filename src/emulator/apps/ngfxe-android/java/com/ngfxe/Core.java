// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.Context;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;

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

    /** Shows a phone's folder in the device's Files app. */
    void open(String folder);

    /** Puts a screenshot among the device's pictures: where it is, in the person's words. */
    String shot(String name, byte[] png) throws IOException;
  }

  /** What the library says of newer versions, from any thread. */
  interface Updates {
    /** How they stand, for the page. */
    void onUpdate(String status);

    /** Opens an address in the person's browser: whether one did. */
    boolean browse(String url);
  }

  /** What the core asks of the device's cameras, and of the app's right to them and to the microphone; from threads of
   * its own. A device is "camera" or "microphone". */
  interface Devices {
    /** The cameras' names, a line each, the one on the back first. */
    String names() throws Exception;

    /** Opens one by its name, for pictures of at least that size: cameraPicture(id, ...) or cameraFailed(id, ...)
     * follows. */
    void open(int id, String name, int across, int down);

    /** Its next picture is wanted: one. */
    void want(int id);

    void close(int id);

    /** Whether the person has allowed it. */
    boolean allowed(String device);

    /** Has Android ask them, and waits for the answer. */
    boolean ask(String device);
  }

  /** The app's cameras. */
  static volatile Devices devices;

  /** What the core says of the flash images it makes from the person's firmware files, from threads of its own. */
  interface Makes {
    /** How one stands, by its name: what is being done, `done` parts of `of`. */
    void making(String image, String stage, int done, int of);

    /** It is over: `+` it is there, `-` and why not, or empty: it was stopped. */
    void made(String image, String how);
  }

  static volatile Updates updates;

  static volatile Makes makes;

  /** The app's pickers. */
  static volatile Files files;

  /** The page shown now; what comes for an earlier one is dropped by its number. */
  static volatile Page shown;

  private static Context app;

  private Core() {}

  /** Loads the library, once for the process, before all else here. Throws a LinkageError where the device cannot. */
  static void load(Context app) {
    Core.app = app;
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

  /** A picture of an open camera: its planes Y, U and V without gaps, the last two at half size, and how many quarter
   * turns clockwise set it upright. */
  static native void cameraPicture(int camera, int width, int height, int quarters, byte[] planes);

  /** A camera does not open, or stopped: why, for the person. */
  static native void cameraFailed(int camera, String why);

  /** The whole work of a files helper's process (FilesService), over two pipes' ends that are the library's from here on:
   * it is back once the app asks no more. */
  static native void serve(int asks, int answers);

  /** How far onWritten is with what the core wrote at `path`: the files that are where the person said, and their bytes.
   * Whether it goes on. */
  static native boolean given(String path, int files, long bytes);

  /** Stops every flash image being made, as the page's Cancel does. */
  static native void cancelMaking();

  /** Files another app gave for the page, copied into the app's own folders: their paths, a line each. */
  static native void shared(String paths);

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

  /** `+` and the cameras' names, or `-` and why there are none. */
  private static String onCameras() {
    Devices d = devices;
    if (d == null) return "-ngfxe has no window";
    try {
      return "+" + d.names();
    } catch (Exception e) {
      Log.w(NgfxeApp.TAG, "the cameras are not listed: " + e.getClass().getSimpleName());
      return "-Android does not list them";
    }
  }

  private static void onCamera(int camera, String name, int width, int height) {
    Devices d = devices;
    if (d != null) d.open(camera, name, width, height);
    else cameraFailed(camera, "ngfxe has no window");
  }

  private static void onCameraWant(int camera) {
    Devices d = devices;
    if (d != null) d.want(camera);
  }

  private static void onCameraClose(int camera) {
    Devices d = devices;
    if (d != null) d.close(camera);
  }

  private static boolean onAllowed(String device) {
    Devices d = devices;
    return d != null && d.allowed(device);
  }

  private static boolean onAskRight(String device) {
    Devices d = devices;
    return d != null && d.ask(device);
  }

  /** `+` and where the file is now, or `-` and why it is not there. */
  private static String onWritten(String path) {
    // the person has said where: that needs no window
    if (Places.has(path)) return put(() -> Places.give(app, new File(path)));
    return put(() -> window().written(path));
  }

  private static void onOpen(String folder) {
    Files f = files;
    if (f != null) f.open(folder);
  }

  /** As onWritten's. */
  private static String onShot(String name, byte[] png) {
    return put(() -> window().shot(name, png));
  }

  /** A file put somewhere for the person. */
  private interface Put {
    String by() throws IOException;
  }

  private static Files window() throws IOException {
    Files f = files;
    if (f == null) throw new IOException("ngfxe has no window");
    return f;
  }

  private static String put(Put one) {
    try {
      return "+" + one.by();
    } catch (IOException | RuntimeException e) {
      Log.w(NgfxeApp.TAG, "not written for the person: " + e.getClass().getSimpleName());
      return "-" + (e.getMessage() == null ? "Android did not take the file" : e.getMessage());
    }
  }

  /** A file of a built-in skin's, as the page has it ("/skins/..."): its bytes, or null. Nothing else of the app's is
   * given, whatever the path. */
  private static byte[] onPageFile(String path) {
    if (!path.startsWith("/skins/") || path.contains("..")) return null;
    try (InputStream in = app.getAssets().open(PageHost.FILES + path)) {
      ByteArrayOutputStream all = new ByteArrayOutputStream(Math.max(in.available(), 1 << 10));
      byte[] buffer = new byte[1 << 16];
      for (int n; (n = in.read(buffer)) > 0; ) all.write(buffer, 0, n);
      return all.toByteArray();
    } catch (IOException e) {
      Log.w(NgfxeApp.TAG, "a built-in skin's file is not read: " + e.getClass().getSimpleName());
      return null;
    }
  }

  /** A files helper for the core: the pipes' ends are its own. */
  private static void onHelp(int number, int asks, int answers) {
    Helpers.start(app, number, asks, answers);
  }

  private static void onHelpOver(int number) {
    Helpers.over(number);
  }

  /** Nothing comes to the place the person chose for `path`. */
  private static void onDropped(String path) {
    new Thread(() -> Places.dropped(app, path), "ngfxe-dropped").start();
  }

  private static void onMaking(String image, String stage, int done, int of) {
    Makes m = makes;
    if (m != null) m.making(image, stage, done, of);
  }

  private static void onMade(String image, String how) {
    Makes m = makes;
    if (m != null) m.made(image, how);
  }
}
