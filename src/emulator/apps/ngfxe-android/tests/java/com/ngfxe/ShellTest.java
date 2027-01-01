// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Objects;

/**
 * What of the shell needs no Android, tested on a computer: `cargo xtask android test`. A test is a static method whose
 * name starts with `test`; the program ends with a failure when one throws.
 */
public final class ShellTest {
  /** The web view never shows a page from outside, whatever asked for it. */
  static void testAPageFromOutsideIsNeverShown() {
    String[] outside = {
      "https://example.com/", "http://example.com/", "https://files.ngfxe.com/registry.json", "https://ngfxe.com/app/",
      "https://in-app.ngfxe.com.example.com/app/", "https://in-app.ngfxe.com@example.com/app/",
      "https://in-app.ngfxe.com:8443/app/", "http://in-app.ngfxe.com/app/", "https://in-app.ngfxe.com",
      "file:///sdcard/a.html", "content://a/b", "ftp://example.com/"
    };
    for (String url : outside) {
      same(Addresses.Way.STAYS, Addresses.of(url, true), url);
    }
    same(Addresses.Way.APP, Addresses.of("https://in-app.ngfxe.com/app/", true), "the page");
  }

  static void testALinkOutOpensInTheBrowserAndNothingElseIsHandedOn() {
    for (String url : new String[] {"https://example.com/a", "http://example.com/", "HTTPS://EXAMPLE.COM/"}) {
      same(true, Addresses.browsers(url), url);
    }
    String[] not = {
      "https://in-app.ngfxe.com/app/", "intent://a#Intent;end", "file:///sdcard/a.html", "content://a/b",
      "javascript:alert(1)", "tel:123", "market://details?id=a", "about:blank"
    };
    for (String url : not) same(false, Addresses.browsers(url), url);
  }

  /** A phone's back camera lies on its side (90 degrees), its front one on the other (270): however the device is held,
   * the picture is upright. */
  static void testACamerasPictureIsUprightHoweverTheDeviceIsHeld() {
    int[] back = {1, 0, 3, 2};
    int[] front = {3, 0, 1, 2};
    for (int display = 0; display < 4; display++) {
      same(back[display], Turning.quarters(90, display, false), "the back camera, turned " + display);
      same(front[display], Turning.quarters(270, display, true), "the front camera, turned " + display);
    }
    same(0, Turning.quarters(0, 0, false), "a tablet's, which lies as it is held");
  }

  static void testACamerasSizeIsTheSmallestThatServesHeldEitherWay() {
    int[][] sizes = {{4000, 3000}, {1920, 1080}, {1280, 720}, {640, 480}, {320, 240}};
    same(3, Turning.size(sizes, 352, 288), "for 352 x 288");
    same(2, Turning.size(sizes, 640, 480), "for 640 x 480, which 480 pixels do not cover on their side");
    same(0, Turning.size(sizes, 1152, 864), "for 1152 x 864");
    same(0, Turning.size(new int[][] {{640, 480}, {320, 240}}, 1152, 864), "the largest where none serves");
  }

  static void testAPlaneComesWithoutTheGapsOfItsRowsAndPixels() {
    byte[] to = {9, 9, 9, 9, 9, 9, 9};
    java.nio.ByteBuffer close = java.nio.ByteBuffer.wrap(new byte[] {1, 2, 0, 3, 4, 0});
    same(3, Turning.plane(close, 3, 1, 2, 1, to, 1), "one row");
    java.nio.ByteBuffer wide = java.nio.ByteBuffer.wrap(new byte[] {5, 0, 6, 0, 7, 0, 8});
    same(7, Turning.plane(wide, 4, 2, 2, 2, to, 3), "two rows, a gap behind each pixel, none behind the last");
    same("[9, 1, 2, 5, 6, 7, 8]", java.util.Arrays.toString(to), "the planes");
  }

  /** Below Android 11 the navigation bar, told though it is away, is no keyboard; a keyboard is told from the glass's foot
   * up, the bar's place with it. */
  static void testTheKeyboardIsToldFromTheNavigationBar() {
    same(0, Keyboard.of(120, 120), "the bar alone");
    same(890, Keyboard.of(890, 120), "a keyboard over the bar's place");
    same(0, Keyboard.of(0, 0), "a device without a bar");
    same(770, Keyboard.of(770, 0), "a keyboard there, or the bar at the side");
  }

  /** A copy says how far it is, and stops when it is told to, having nothing to say of itself. */
  static void testACopyIsWholeOrStopped() throws IOException {
    byte[] given = new byte[5 << 20];
    for (int i = 0; i < given.length; i++) given[i] = (byte) (i * 31 >> 8);
    ByteArrayOutputStream whole = new ByteArrayOutputStream();
    new Copying(given.length, (done, all) -> {}).copy(new ByteArrayInputStream(given), whole);
    same(true, Arrays.equals(given, whole.toByteArray()), "every byte");

    Copying[] job = new Copying[1];
    long[] said = new long[2];
    job[0] =
        new Copying(
            given.length,
            (done, all) -> {
              said[0] = done;
              said[1] = all;
              job[0].cancel();
            });
    // a slow place: the first portion is said, and it is stopped there
    OutputStream slow =
        new OutputStream() {
          @Override
          public void write(int b) {}

          @Override
          public void write(byte[] b, int from, int length) {
            sleep(250);
          }
        };
    try {
      job[0].copy(new ByteArrayInputStream(given), slow);
      throw new AssertionError("it went on");
    } catch (Copying.Stopped e) {
      same("", e.getMessage(), "nothing to say");
    }
    same(1L << 20, said[0], "what was copied");
    same((long) given.length, said[1], "of how much");
  }

  private static void sleep(long ms) {
    try {
      Thread.sleep(ms);
    } catch (InterruptedException e) {
      throw new IllegalStateException(e);
    }
  }

  /** An app that was ended while it saved: its next start takes away what is not whole, once, and names it. */
  static void testAFileCutShortIsTakenAwayAtTheNextStart() throws IOException {
    File folder = new File(Files.createTempDirectory("ngfxe-cut").toFile(), "saving");
    CutShort cut = new CutShort(folder);
    Kept kept = new Kept();
    same(null, cut.left(kept), "nothing was being saved");
    File whole = cut.begin("content://a/1", "whole.gif");
    File first = cut.begin("content://a/2", "a b.gif");
    cut.begin("content://a/3", "c.zip");
    CutShort.end(whole);
    same(true, first.isFile(), "each has its own note");
    String said = new CutShort(folder).left(kept);
    Collections.sort(kept.gone);
    same(Arrays.asList("content://a/2", "content://a/3"), kept.gone, "only what is not whole");
    same("ngfxe was ended while it saved a b.gif, c.zip. Save it again.", said, "each by its name");
    same(null, cut.left(kept), "once");

    cut.begin("content://a/4", "d.gif");
    kept.gives = false;
    said = cut.left(kept);
    same(
        "ngfxe was ended while it saved d.gif. What is there of d.gif is not complete. Save it again.", said, "it stays");
  }

  static void testASaveOfManyCutShortIsSaidByItsFolder() throws IOException {
    File folder = new File(Files.createTempDirectory("ngfxe-cut").toFile(), "saving");
    CutShort cut = new CutShort(folder);
    Kept kept = new Kept();
    cut.into("content://a", "Documents/Nokia");
    cut.begin("content://a/7", "e.gif");
    cut.next("content://a", "f.gif");
    String said = cut.left(kept);
    same(Arrays.asList("content://a/7"), kept.gone, "what was begun");
    same(Arrays.asList("content://a f.gif"), kept.empty, "what was about to be");
    same(
        "ngfxe was ended while it saved files to Documents/Nokia. Not all of them are there. Save them again.",
        said,
        "the rest is missing, and nobody would know");
    same(0, folder.list().length, "no note stays");
  }

  static void testWhyAFileWasNotSavedSaysWhatIsLeft() {
    same("a.gif was not saved: no room.", CutShort.words("a.gif", "no room", false, true), "nothing is left");
    same(
        "a.gif was not saved: no room. The older file of that name is gone.",
        CutShort.words("a.gif", "no room", true, true),
        "the person's own");
    same(
        "a.gif was not saved: no room. What is there of it is not complete.",
        CutShort.words("a.gif", "no room", true, false),
        "a part");
  }

  /** The person's documents, as {@link CutShort} has them. */
  private static final class Kept implements CutShort.Documents {
    final List<String> gone = new ArrayList<>();
    final List<String> empty = new ArrayList<>();
    boolean gives = true;

    @Override
    public boolean delete(String address) {
      return gives && gone.add(address);
    }

    @Override
    public void deleteEmpty(String folder, String name, long since) {
      empty.add(folder + " " + name);
    }
  }

  /** The device's sound, as {@link SoundRules} has it. */
  private static final class Device implements SoundRules.Device {
    boolean gives = true;
    boolean ours;
    boolean hushed;
    String said = "";

    @Override
    public boolean take() {
      return ours = gives;
    }

    @Override
    public void giveBack() {
      ours = false;
    }

    @Override
    public void hush(boolean on) {
      hushed = on;
    }

    @Override
    public void say(String words) {
      said += words;
    }
  }

  static void testTheNokiaTakesTheSoundWhileItSoundsAndGivesItBack() {
    Device d = new Device();
    SoundRules r = new SoundRules(d);
    r.look(10_000, false, false);
    same(false, d.ours, "a quiet Nokia leaves others' music alone");
    r.look(10_200, true, false);
    same(true, d.ours, "it rings");
    r.look(12_000, false, false);
    same(true, d.ours, "a rest between two tones");
    r.look(10_200 + SoundRules.QUIET_MS, false, false);
    same(false, d.ours, "over");
    same(false, d.hushed, "never hushed");
  }

  static void testAnotherProgramsSoundHushesIt() {
    Device d = new Device();
    SoundRules r = new SoundRules(d);
    r.look(10_000, true, false);
    r.lost(false);
    same(true, d.hushed, "an alarm");
    r.look(11_000, true, false);
    same(true, d.hushed, "still");
    r.given();
    same(false, d.hushed, "over");
    r.lost(true);
    r.look(12_000, true, false);
    same(true, d.hushed, "a player that keeps the sound");
    r.touched();
    r.look(12_200, true, false);
    same(true, d.ours && !d.hushed, "until the person comes back to the Nokia");
  }

  static void testACallHushesItAndARefusedSoundIsAskedForAgain() {
    Device d = new Device();
    SoundRules r = new SoundRules(d);
    r.look(10_000, true, true);
    same(true, d.hushed && !d.ours, "a call: nothing is asked for");
    d.gives = false;
    r.look(10_200, true, false);
    same(true, d.hushed, "refused");
    d.gives = true;
    r.look(10_400, true, false);
    same(true, d.hushed, "not asked again at once");
    r.look(10_200 + SoundRules.AGAIN_MS, true, false);
    same(true, d.ours && !d.hushed, "given");
  }

  static void testSilentModeAndPulledHeadphonesLastUntilAVolumeKey() {
    Device d = new Device();
    SoundRules r = new SoundRules(d);
    r.look(10_000, true, false);
    r.silence("On silent.");
    r.silence("Headphones.");
    r.look(10_100, false, false);
    same("", d.said, "nothing is missed yet, so nothing is said");
    r.look(10_150, true, false);
    r.look(10_160, true, false);
    same("On silent.", d.said, "the first reason, once, with the first sound that is missed");
    r.touched();
    r.look(10_200, true, false);
    same(true, d.hushed && !d.ours, "a touch does not undo it");
    r.volume();
    r.look(10_400, true, false);
    same(true, d.ours && !d.hushed, "a volume key does");
    r.leave();
    same(false, d.ours, "out of sight");
  }

  static void testAnotherAppsNameNeverLeavesTheFolderItIsPutIn() {
    String[][] names = {
      {"Nokia 6230.nor", "Nokia 6230.nor"}, {"../../files/data/x.nor", "x.nor"}, {"a\\b.zip", "b.zip"},
      {"..", "file"}, {"", "file"}, {".hidden", "hidden"}, {"a\nb\u0000.nor", "a_b_.nor"}, {"primary:a?.wav", "primary_a_.wav"}
    };
    for (String[] n : names) same(n[1], FileNames.clean(n[0]), n[0]);
    String longest = FileNames.clean("n".repeat(400) + ".nor");
    same(120, longest.length(), "a long name");
    same(true, longest.endsWith("n.nor"), "its end stays");
  }

  static void testAPlaceInDocumentsIsNamedWithItsFolderOnEveryAndroid() {
    String[][] places = {
      {"primary:Documents/stop-whole", "Documents/stop-whole"}, {"home:stop-whole", "Documents/stop-whole"},
      {"home:trip/a: b.txt", "Documents/trip/a: b.txt"}, {"home:", "Documents"}, {"primary:Music/a.wav", "Music/a.wav"},
      {"1A2B-3C4D:Nokia", "Nokia"}, {"primary:", ""}
    };
    for (String[] p : places) same(p[1], FileNames.place(p[0]), p[0]);
    same("Download/ngfxe-two.bmp", FileNames.download("msf:31", "ngfxe-two.bmp"), "a document of the downloads");
    same("Download", FileNames.download("downloads", "Downloads"), "their folder");
  }

  static void testOnlyPicturesSoundsAndFilmsAreShownAlone() {
    String[][] fields = {
      {"image/*", "image/*"}, {".webp,.png,image/webp,image/png", "image/webp,image/png"}, {"audio/*,video/*,.amr", "audio/*,video/*"},
      {"", ""}, {"*/*", ""}, {".jad,text/vnd.sun.j2me.app-descriptor", ""}, {".vcf,text/vcard", ""}, {".rtttl,.txt", ""},
      {"image/png,application/zip", ""}
    };
    for (String[] f : fields) same(f[1], String.join(",", FileNames.media(f[0].split(","))), f[0]);
  }

  /** The Files app and who takes a file from it name them by what the app gave them, or by anything they like. */
  static void testNoNameLeadsOutOfThePhonesFolders() throws IOException {
    File files = Files.createTempDirectory("ngfxe-inside").toFile();
    try {
      File top = new File(files, "data/phones");
      File shot = new File(top, "nokia-6220/screenshots/1.png");
      File secret = new File(files, "config/registries.json");
      for (File f : new File[] {shot, secret, new File(files, "data/phones-old/2.png")}) {
        same(true, f.getParentFile().mkdirs() && f.createNewFile(), f.getPath());
      }
      same("nokia-6220/screenshots/1.png", Inside.id(top, shot), "a file's name");
      for (File f : new File[] {top, shot.getParentFile(), shot}) same(f, Inside.file(top, Inside.id(top, f)), f.getPath());
      String[] out = {
        "", "..", "../..", "../../config/registries.json", "nokia-6220/../../../config/registries.json", "../phones-old/2.png",
        "nokia-6220/..", "nokia-6220/../nokia-6220", "./nokia-6220", "nokia-6220/", "/nokia-6220", "nokia-6220//screenshots",
        secret.getPath(), "nokia-6220/none"
      };
      for (String id : out) same(null, found(top, id), id);
      try {
        Files.createSymbolicLink(new File(top, "link").toPath(), secret.getParentFile().toPath());
        Files.createSymbolicLink(new File(top, "link.json").toPath(), secret.toPath());
      } catch (IOException e) {
        // a computer where only an administrator makes links: the others try this
        return;
      }
      for (String id : new String[] {"link", "link.json", "link/registries.json"}) same(null, found(top, id), id);
    } finally {
      delete(files);
    }
  }

  private static File found(File top, String id) {
    try {
      return Inside.file(top, id);
    } catch (FileNotFoundException e) {
      return null;
    }
  }

  private static void delete(File f) throws IOException {
    File[] in = Files.isSymbolicLink(f.toPath()) ? null : f.listFiles();
    if (in != null) for (File one : in) delete(one);
    Files.delete(f.toPath());
  }

  static void testAFolderHoldsWhatIsInItAndNotWhatBeginsLikeIt() {
    Object[][] of = {
      {Inside.TOP, "a", true}, {Inside.TOP, Inside.TOP, false}, {"a", "a/b/c", true}, {"a", "a", false}, {"a", "ab/c", false}
    };
    for (Object[] o : of) same(o[2], Inside.holds((String) o[0], (String) o[1]), o[0] + " " + o[1]);
    same(false, Inside.under(new File("/x/phones"), new File("/x/phones-old")), "another folder");
  }

  static void testTwoFilesOfOneNameLieSideBySide() throws IOException {
    File folder = Files.createTempDirectory("ngfxe-names").toFile();
    try {
      for (String name : new String[] {"a.b.nor", "a.b (2).nor", "a.b (3).nor"}) {
        File at = FileNames.free(folder, "a.b.nor");
        same(name, at.getName(), "the next one's name");
        same(true, at.createNewFile(), name);
      }
      same("plain", FileNames.free(folder, "plain").getName(), "a name without an end");
    } finally {
      for (File f : folder.listFiles()) f.delete();
      folder.delete();
    }
  }

  static void testThePageReachesNoNetwork() {
    for (String url : new String[] {"https://files.ngfxe.com/registry.json", "https://example.com/a.png"}) {
      same(Addresses.Way.REFUSED, Addresses.of(url, false), url);
    }
  }

  public static void main(String[] args) throws Exception {
    int failed = 0;
    int run = 0;
    for (java.lang.reflect.Method m : ShellTest.class.getDeclaredMethods()) {
      if (!m.getName().startsWith("test")) continue;
      run++;
      try {
        m.invoke(null);
        System.out.println("ok      " + m.getName());
      } catch (java.lang.reflect.InvocationTargetException e) {
        failed++;
        System.out.println("FAILED  " + m.getName() + ": " + e.getCause());
      }
    }
    System.out.println(run + " run, " + failed + " failed");
    System.exit(failed == 0 && run > 0 ? 0 : 1);
  }

  private static void same(Object want, Object got, String what) {
    if (!Objects.equals(want, got)) throw new AssertionError(what + ": " + got + ", not " + want);
  }
}
