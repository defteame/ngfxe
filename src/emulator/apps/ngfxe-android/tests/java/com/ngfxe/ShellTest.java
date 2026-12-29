// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import com.sun.net.httpserver.HttpServer;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * What of the shell needs no Android, tested on a computer: `cargo xtask android test`. A test is a static method whose
 * name starts with `test`; the program ends with a failure when one throws.
 */
public final class ShellTest {
  private static final Map<String, String> NOTHING_ASKED = Collections.emptyMap();

  /** The web view never shows a page from outside, whatever asked for it and over either core. */
  static void testAPageFromOutsideIsNeverShown() {
    String[] outside = {
      "https://example.com/", "http://example.com/", "https://files.ngfxe.com/registry.json", "https://ngfxe.com/app/",
      "https://in-app.ngfxe.com.example.com/app/", "https://in-app.ngfxe.com@example.com/app/",
      "https://in-app.ngfxe.com:8443/app/", "http://in-app.ngfxe.com/app/", "https://in-app.ngfxe.com",
      "file:///sdcard/a.html", "content://a/b", "ftp://example.com/"
    };
    for (String url : outside) {
      for (String method : new String[] {"GET", "POST"}) {
        for (boolean nativeCore : new boolean[] {true, false}) {
          same(Addresses.Way.STAYS, Addresses.of(url, method, true, nativeCore), method + " " + url);
        }
      }
    }
    same(Addresses.Way.APP, Addresses.of("https://in-app.ngfxe.com/app/", "GET", true, true), "the page");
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

  /** The device's sound, as {@link SoundRules} has it. */
  private static final class Device implements SoundRules.Device {
    boolean gives = true;
    boolean ours;
    boolean hushed;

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
    same(true, r.silence(), "the first time is news");
    same(false, r.silence(), "the second is not");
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

  static void testOnlyTheRegistryItselfIsAskedAndOverHttps() {
    same(Addresses.Way.REGISTRY, Addresses.of("https://files.ngfxe.com/registry.json", "GET", false, false), "it");
    String[] others = {
      "http://files.ngfxe.com/registry.json", "https://files.ngfxe.com:8443/registry.json",
      "https://files.ngfxe.com.example.com/registry.json", "https://files.ngfxe.com@example.com/registry.json",
      "https://example.com/https://files.ngfxe.com/registry.json", "https://ngfxe.com/registry.json"
    };
    for (String url : others) same(Addresses.Way.NETWORK, Addresses.of(url, "GET", false, false), url);
    same(Addresses.Way.NETWORK, Addresses.of("https://files.ngfxe.com/a", "POST", false, false), "no other method");
  }

  static void testOverTheNativeCoreThePageReachesNoNetwork() {
    for (String url : new String[] {"https://files.ngfxe.com/registry.json", "https://example.com/a.png"}) {
      same(Addresses.Way.REFUSED, Addresses.of(url, "GET", false, true), url);
    }
  }

  static void testTheBytesOfTheRegistryComeAsTheyAreWholeAndInPart() throws IOException {
    byte[] file = new byte[300_000];
    for (int i = 0; i < file.length; i++) file[i] = (byte) (i * 7 + i / 251);
    try (Server s = new Server()) {
      s.answers("/whole", 200, file, "ETag", "\"a\"", "Set-Cookie", "id=1");
      s.answers("/part", 206, Arrays.copyOfRange(file, 10, 20), "Content-Range", "bytes 10-19/300000");
      Registry.Answer whole = Registry.ask(s.at("/whole"), NOTHING_ASKED);
      same(200, whole.status, "status");
      same(true, Arrays.equals(file, bytes(whole.body)), "its bytes");
      same("\"a\"", whole.headers.get("ETag"), "its tag");
      same("300000", whole.headers.get("Content-Length"), "its length");
      same("https://in-app.ngfxe.com", whole.headers.get("Access-Control-Allow-Origin"), "the page may read it");
      same(null, whole.headers.get("Set-Cookie"), "no cookie reaches the page");
      Registry.Answer part = Registry.ask(s.at("/part"), Collections.singletonMap("Range", "bytes=10-19"));
      same(206, part.status, "status");
      same(true, Arrays.equals(Arrays.copyOfRange(file, 10, 20), bytes(part.body)), "its bytes");
      same("bytes 10-19/300000", part.headers.get("Content-Range"), "which part");
      same(Arrays.asList("/whole agent=ngfxe range=null cookie=null", "/part agent=ngfxe range=bytes=10-19 cookie=null"),
          s.asked, "what the server was told");
    }
  }

  static void testARedirectIsFollowedNowhere() throws IOException {
    try (Server other = new Server(); Server s = new Server()) {
      other.answers("/a", 200, new byte[] {1});
      s.answers("/here", 200, new byte[] {1});
      for (int status : new int[] {301, 302, 303, 307, 308}) {
        s.answers("/to" + status, status, new byte[0], "Location", other.at("/a"));
        s.answers("/in" + status, status, new byte[0], "Location", s.at("/here"));
        for (String from : new String[] {"/to", "/in"}) {
          Registry.Answer a = Registry.ask(s.at(from + status), NOTHING_ASKED);
          same(504, a.status, from + status);
          same(0, bytes(a.body).length, from + status);
        }
      }
      same(Collections.emptyList(), other.asked, "the other host was asked nothing");
      same(10, s.asked.size(), "nor this one twice");
    }
  }

  static void testAnErrorAndASilentServerAreAnswersWithoutABody() throws IOException {
    String gone;
    try (Server s = new Server()) {
      s.answers("/missing", 404, new byte[] {1, 2, 3});
      Registry.Answer a = Registry.ask(s.at("/missing"), NOTHING_ASKED);
      same(404, a.status, "status");
      same(0, bytes(a.body).length, "no body");
      gone = s.at("/missing");
    }
    same(504, Registry.ask(gone, NOTHING_ASKED).status, "nobody there");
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

  private static byte[] bytes(InputStream in) throws IOException {
    ByteArrayOutputStream out = new ByteArrayOutputStream();
    byte[] some = new byte[8192];
    for (int n; (n = in.read(some)) >= 0; ) out.write(some, 0, n);
    return out.toByteArray();
  }

  /** A server on this computer, and what it was asked. */
  private static final class Server implements AutoCloseable {
    final List<String> asked = new CopyOnWriteArrayList<>();
    private final HttpServer server = HttpServer.create(new InetSocketAddress(InetAddress.getLoopbackAddress(), 0), 0);

    Server() throws IOException {
      server.start();
    }

    String at(String path) {
      return "http://" + server.getAddress().getAddress().getHostAddress() + ":" + server.getAddress().getPort() + path;
    }

    void answers(String path, int status, byte[] body, String... headers) {
      server.createContext(
          path,
          e -> {
            asked.add(path + " agent=" + e.getRequestHeaders().getFirst("User-Agent") + " range="
                + e.getRequestHeaders().getFirst("Range") + " cookie=" + e.getRequestHeaders().getFirst("Cookie"));
            for (int i = 0; i < headers.length; i += 2) e.getResponseHeaders().add(headers[i], headers[i + 1]);
            e.sendResponseHeaders(status, body.length == 0 ? -1 : body.length);
            if (body.length > 0) e.getResponseBody().write(body);
            e.close();
          });
    }

    @Override
    public void close() {
      server.stop(0);
    }
  }
}
