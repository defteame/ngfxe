// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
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
