// SPDX-License-Identifier: MPL-2.0
// Tests of the browser drivers: cdp.mjs's deadlines, window-error hook, downloads, start, web-view switches, close,
// worker hold, touch guard and folder for what a page saves (both in a real Chrome, skipped without one); bidi.mjs's
// downloads; and find.mjs. Most run over a fake socket or browser process of the test's own.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { EventEmitter } from "node:events";
import { createServer } from "node:http";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { PassThrough } from "node:stream";
import { after, test } from "node:test";

import {
  Cdp,
  chromeDownloads,
  closeBrowser,
  DEADLINE,
  DEADLINES,
  deadlineOf,
  devToolsUrl,
  findChrome,
  launch,
  openPage,
  sleep,
  startChrome,
  until,
  webViewArgs,
  WINDOW_ERRORS,
} from "./cdp.mjs";
import { Bidi, firefoxDownloads } from "./bidi.mjs";
import { BROWSERS, findBrowser } from "./find.mjs";

// a deadline's timer keeps no program alive (a real socket does), so this handle keeps the test running
const alive = setInterval(() => {}, 60_000);
after(() => {
  clearInterval(alive);
});

/// A client over a socket that records what is sent and answers only when told.
function client() {
  const cdp = new Cdp("ws://unused");
  const sent = [];
  cdp.ws = {
    send: (text) => {
      sent.push(JSON.parse(text));
    },
    close: () => {},
  };
  const answer = (id, result = {}) => {
    cdp.dispatch({ id, result });
  };
  return { cdp, sent, answer };
}

/// An empty file at `rel` under a fresh home: the home and the file.
function fakeHome(rel) {
  const home = mkdtempSync(join(tmpdir(), "ngfxe-find-"));
  const file = join(home, rel);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, "");
  return { home, file };
}

test("each platform's Chrome for Testing and Firefox in the Puppeteer cache is found, the newest version first", () => {
  for (const [name, b] of Object.entries(BROWSERS)) {
    for (const exe of b.inCache) {
      const { home } = fakeHome(join(".cache/puppeteer", b.cache, "100.0.0", exe));
      try {
        const newest = join(home, ".cache/puppeteer", b.cache, "200.0.0", exe);
        mkdirSync(dirname(newest), { recursive: true });
        writeFileSync(newest, "");
        assert.equal(findBrowser(name, { env: {}, home, installed: [] }), newest, `${name}: ${exe}`);
      } finally {
        rmSync(home, { recursive: true, force: true });
      }
    }
  }
});

test("a variable naming a file is found before the cache; one naming no file is passed over; none at all is null", () => {
  for (const [name, b] of Object.entries(BROWSERS)) {
    const { home, file } = fakeHome(join(".cache/puppeteer", b.cache, "1.0.0", b.inCache[0]));
    try {
      const own = join(home, "own-browser");
      writeFileSync(own, "");
      const find = (env, installed = []) => findBrowser(name, { env, home, installed });
      assert.equal(find({ [b.variable]: own }), own, name);
      assert.equal(find({ [b.variable]: join(home, "missing") }), file, name);
      assert.equal(find({ [b.variable]: home }), file, `${name}: a folder is no browser`);
      rmSync(join(home, ".cache"), { recursive: true });
      assert.equal(find({}, [own]), own, `${name}: an installed one`);
      assert.equal(find({}), null, name);
    } finally {
      rmSync(home, { recursive: true, force: true });
    }
  }
});

test("`find.mjs chrome|firefox` prints the path it finds; another word is a usage error", () => {
  const find = fileURLToPath(new URL("./find.mjs", import.meta.url));
  for (const [name, b] of Object.entries(BROWSERS)) {
    const { home, file } = fakeHome(join(".cache/puppeteer", b.cache, "1.0.0", b.inCache[0]));
    try {
      const r = spawnSync(process.execPath, [find, name], {
        env: { ...process.env, HOME: home, USERPROFILE: home, [b.variable]: "" },
        encoding: "utf8",
      });
      assert.equal(r.status, 0, r.stderr);
      assert.equal(r.stdout.trim(), file);
    } finally {
      rmSync(home, { recursive: true, force: true });
    }
  }
  const r = spawnSync(process.execPath, [find, "safari"], { encoding: "utf8" });
  assert.equal(r.status, 2);
  assert.match(r.stderr, /^usage: node tools\/browser\/find\.mjs chrome\|firefox/);
});

test("a call never answered fails at its deadline, its error naming its method", async () => {
  const { cdp, sent } = client();
  const t = Date.now();
  await assert.rejects(cdp.send("Page.captureScreenshot", { format: "png" }, "s1", { deadline: 80 }), {
    message: "Page.captureScreenshot: no answer in 0.08 s",
  });
  const took = Date.now() - t;
  assert.ok(took >= 70 && took < 2000, `failed after ${took} ms`);
  assert.equal(sent.length, 1);
  assert.equal(sent[0].method, "Page.captureScreenshot");
  // nothing left waiting
  assert.equal(cdp.pending.size, 0);
});

test("a call answered in time is answered as it was, and its late twin's answer is let go", async () => {
  const { cdp, sent, answer } = client();
  const p = cdp.send("Runtime.evaluate", { expression: "1" }, "s1", { deadline: 1000 });
  answer(sent[0].id, { result: { value: 1 } });
  assert.deepEqual(await p, { result: { value: 1 } });
  // a call that failed at its deadline: a later answer changes nothing
  const late = cdp.send("Page.navigate", { url: "about:blank" }, "s1", { deadline: 30 });
  await assert.rejects(late, /Page\.navigate: no answer in 0\.03 s/);
  answer(sent[1].id, { frameId: "f" });
  assert.equal(cdp.pending.size, 0);
});

test("a call given no deadline waits for its answer", async () => {
  const { cdp, sent, answer } = client();
  const p = cdp.send("Runtime.evaluate", { expression: "probe()" }, "s1", { deadline: 0 });
  await new Promise((ok) => setTimeout(ok, 120));
  assert.equal(cdp.pending.size, 1);
  answer(sent[0].id, { result: { value: "done" } });
  assert.deepEqual(await p, { result: { value: "done" } });
});

test("the connection closing fails whatever waits, its deadline let go", async () => {
  const { cdp } = client();
  const p = cdp.send("Page.captureScreenshot", {}, "s1", { deadline: 5000 });
  // the socket's close (a browser gone), as `open` sets it up
  cdp.closed = true;
  for (const [, w] of cdp.pending) w.fail(new Error(`${w.method}: the browser's DevTools connection closed`));
  cdp.pending.clear();
  await assert.rejects(p, /the browser's DevTools connection closed/);
  await assert.rejects(cdp.send("Page.navigate", {}), /connection closed/);
});

test("the deadlines: a capture's and a navigation's short, an evaluation's longer, the rest the default", () => {
  assert.equal(deadlineOf("Page.captureScreenshot"), DEADLINES["Page.captureScreenshot"]);
  assert.equal(deadlineOf("Page.navigate"), DEADLINES["Page.navigate"]);
  assert.ok(deadlineOf("Runtime.evaluate") > deadlineOf("Page.captureScreenshot"));
  assert.equal(deadlineOf("Input.dispatchMouseEvent"), DEADLINE);
  assert.equal(deadlineOf("Page.captureScreenshot", 0), 0);
  assert.equal(deadlineOf("Page.captureScreenshot", 120_000), 120_000);
});

test("the window's own errors said as console errors: one with no Error of its own, never one the DevTools report", () => {
  // the hook over a window and a console of the test's own
  const listeners = [];
  const said = [];
  const window = { addEventListener: (type, f) => listeners.push([type, f]) };
  const console = { error: (t) => said.push(t) };
  new Function("window", "console", WINDOW_ERRORS)(window, console);
  assert.deepEqual(
    listeners.map(([t]) => t),
    ["error"],
  );
  const [, on] = listeners[0];
  // a ResizeObserver's loop: an error event with no Error
  on({ message: "ResizeObserver loop completed with undelivered notifications", error: null });
  // a thrown Error: the DevTools' Runtime.exceptionThrown says it
  on({ message: "Uncaught Error: thrown", error: new Error("thrown") });
  assert.deepEqual(said, ["window error: ResizeObserver loop completed with undelivered notifications"]);
});

// — the page's downloads (`chromeDownloads`), Chrome's events dispatched to a client of the test's own —

/// The downloads into a fresh folder over `client()`'s socket, with the download-behaviour call answered;
/// `told(method, params)` sends it one of Chrome's events.
async function downloadsOver() {
  const { cdp, sent, answer } = client();
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-cdp-dl-"));
  const made = chromeDownloads(cdp, dir);
  answer(sent[0].id);
  return { dl: await made, dir, sent, told: (method, params) => cdp.dispatch({ method, params }) };
}

test("a download is answered once Chrome says it completed and its file holds the bytes counted, under its name", async () => {
  const { dl, dir, sent, told } = await downloadsOver();
  try {
    assert.deepEqual(sent[0].params, { behavior: "allowAndName", downloadPath: dir, eventsEnabled: true });
    told("Browser.downloadWillBegin", { guid: "g1", suggestedFilename: "pkg.ngfxe-skin", url: "blob:x" });
    // an empty file, Chrome still writing: not returned, and the wait says what it saw
    writeFileSync(join(dir, "g1"), "");
    told("Browser.downloadProgress", { guid: "g1", state: "inProgress", receivedBytes: 4, totalBytes: 8 });
    await assert.rejects(dl.wait("pkg.ngfxe-skin", 300), {
      message:
        "timed out waiting for a pkg.ngfxe-skin download: the last seen pkg.ngfxe-skin inProgress, 4 of 8 B counted, " +
        "0 B on disk",
    });
    // completed, its file still short: not returned
    told("Browser.downloadProgress", { guid: "g1", state: "completed", receivedBytes: 8, totalBytes: 8 });
    await assert.rejects(dl.wait("pkg.ngfxe-skin", 300), /completed, 8 of 8 B counted, 0 B on disk$/);
    // whole: returned under the page's name, in its own folder; and never again
    writeFileSync(join(dir, "g1"), "12345678");
    const got = await dl.wait(".ngfxe-skin", 1000);
    assert.equal(got, join(dir, "g1.d", "pkg.ngfxe-skin"));
    assert.equal(readFileSync(got, "utf8"), "12345678");
    assert.ok(!existsSync(join(dir, "g1")), "the guid's file moved, not copied");
    await assert.rejects(dl.wait(".ngfxe-skin", 300), {
      message: "timed out waiting for a .ngfxe-skin download: none of that name waiting (begun: pkg.ngfxe-skin)",
    });
  } finally {
    dl.stop();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("two downloads of one name are answered in the order they began; a cancelled one fails at once", async () => {
  const { dl, dir, told } = await downloadsOver();
  try {
    told("Browser.downloadWillBegin", { guid: "a", suggestedFilename: "phone.zip", url: "blob:a" });
    told("Browser.downloadWillBegin", { guid: "b", suggestedFilename: "phone.zip", url: "blob:b" });
    // the second is whole first, with no known length (what Chrome received)
    writeFileSync(join(dir, "b"), "ab");
    told("Browser.downloadProgress", { guid: "b", state: "completed", receivedBytes: 2, totalBytes: 0 });
    const first = dl.wait(".zip", 2000);
    await sleep(300);
    writeFileSync(join(dir, "a"), "abc");
    told("Browser.downloadProgress", { guid: "a", state: "completed", receivedBytes: 3, totalBytes: 3 });
    // each under the same name, each with its own bytes
    const [one, two] = [await first, await dl.wait(".zip", 1000)];
    assert.deepEqual([one, two], [join(dir, "a.d", "phone.zip"), join(dir, "b.d", "phone.zip")]);
    assert.deepEqual([readFileSync(one, "utf8"), readFileSync(two, "utf8")], ["abc", "ab"]);
    told("Browser.downloadWillBegin", { guid: "c", suggestedFilename: "late.zip", url: "blob:c" });
    told("Browser.downloadProgress", { guid: "c", state: "canceled", receivedBytes: 1, totalBytes: 9 });
    const t = Date.now();
    await assert.rejects(dl.wait(".zip", 5000), {
      message: "a .zip download: Chrome cancelled it (late.zip canceled, 1 of 9 B counted, no file)",
    });
    assert.ok(Date.now() - t < 1000, `failed after ${String(Date.now() - t)} ms`);
  } finally {
    dl.stop();
    rmSync(dir, { recursive: true, force: true });
  }
});

// — Firefox's downloads (bidi.mjs's `firefoxDownloads`), over a BiDi client of the test's own —

/// A BiDi client over a socket that answers each call as `answer` says; `told(method, params)` sends it an event.
function bidiClient(answer) {
  const bidi = new Bidi("ws://unused");
  bidi.ws = {
    send: (text) => {
      const { id, method } = JSON.parse(text);
      queueMicrotask(() => bidi.dispatch({ id, ...answer(method) }));
    },
    close: () => {},
  };
  return { bidi, told: (method, params) => bidi.dispatch({ type: "event", method, params }) };
}

test("a Firefox that refuses the download events' subscription has none: its caller waits on the folder", async () => {
  const { bidi } = bidiClient(() => ({ type: "error", error: "invalid argument", message: "unknown event" }));
  assert.equal(await firefoxDownloads(bidi), null);
});

test("a Firefox download is answered once it ended complete and its file is in place, under its name, once", async () => {
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-bidi-dl-"));
  const { bidi, told } = bidiClient(() => ({ type: "success", result: {} }));
  const dl = await firefoxDownloads(bidi);
  try {
    // Firefox's own name for it, as an earlier file holds the page's
    const file = join(dir, "pkg(1).ngfxe-skin");
    told("browsingContext.downloadWillBegin", { navigation: "n1", url: "blob:x", suggestedFilename: "pkg.ngfxe-skin" });
    // ended, its file still coming (a `.part` beside an empty one): not returned, and the wait says what it saw
    writeFileSync(file, "");
    writeFileSync(`${file}.part`, "12");
    told("browsingContext.downloadEnd", { navigation: "n1", url: "blob:x", status: "complete", filepath: file });
    await assert.rejects(dl.wait(".ngfxe-skin", 300), {
      message:
        "timed out waiting for a .ngfxe-skin download: the last seen " +
        `pkg.ngfxe-skin complete, ${file} not in place`,
    });
    // in place: returned under the page's name, in its own folder; and never again
    rmSync(`${file}.part`);
    writeFileSync(file, "1234");
    const got = await dl.wait(".ngfxe-skin", 1000);
    assert.equal(got, join(dir, "download-1", "pkg.ngfxe-skin"));
    assert.equal(readFileSync(got, "utf8"), "1234");
    await assert.rejects(dl.wait(".ngfxe-skin", 300), {
      message: "timed out waiting for a .ngfxe-skin download: none of that name waiting (begun: pkg.ngfxe-skin)",
    });
    // a cancelled one fails at once
    const late = { navigation: "n2", url: "blob:y" };
    told("browsingContext.downloadWillBegin", { ...late, suggestedFilename: "late.ngfxe-skin" });
    told("browsingContext.downloadEnd", { ...late, status: "canceled" });
    await assert.rejects(dl.wait(".ngfxe-skin", 5000), {
      message: "a .ngfxe-skin download: Firefox cancelled it (late.ngfxe-skin canceled, no file named)",
    });
  } finally {
    dl.stop();
    rmSync(dir, { recursive: true, force: true });
  }
});

// — Chrome's start (`devToolsUrl`, `startChrome`), over a fake browser of the test's own —

/// A fake browser process: stderr is a stream the test writes, exit an event the test sends.
function fakeChrome() {
  const proc = new EventEmitter();
  proc.stderr = new PassThrough();
  proc.exitCode = null;
  proc.pid = 0;
  proc.killed = false;
  proc.exit = (code) => {
    proc.exitCode = code;
    proc.emit("exit", code, null);
  };
  return proc;
}

const profileDir = () => mkdtempSync(join(tmpdir(), "ngfxe-cdp-test-"));
const QUICK = { quiet: 150, cap: 2000, poll: 20 };

/// The test's own clock for a start's or a close's waits (`setTimeout`, `setInterval`, `Date`), so a loaded host's
/// speed changes nothing: its returned `run(ms)` moves it on 10 ms at a time, the streams' events and the promises
/// settled between.
function testsClock(t) {
  t.mock.timers.enable({ apis: ["setTimeout", "setInterval", "Date"], now: 1_000_000 });
  return async (ms) => {
    for (let i = 0; i < ms; i += 10) {
      t.mock.timers.tick(10);
      await new Promise((ok) => setImmediate(ok));
    }
  };
}

/// How `p` ended (its value or its error) and when, on the test's clock; never an unhandled refusal.
const settled = (p) =>
  p.then(
    (value) => ({ value, at: Date.now() }),
    (error) => ({ error, at: Date.now() }),
  );

test("a silent browser fails its start once it shows no progress, its time said", async (t) => {
  const run = testsClock(t);
  const dir = profileDir();
  const t0 = Date.now();
  const ended = settled(devToolsUrl(fakeChrome(), dir, QUICK));
  await run(1500);
  const { error, at } = await ended;
  assert.match(String(error), /^Error: no DevTools URL in \d+ s/);
  // past its quiet wait, at the first poll after it
  assert.ok(at - t0 > QUICK.quiet && at - t0 <= QUICK.quiet + 2 * QUICK.poll, `${String(at - t0)} ms`);
  rmSync(dir, { recursive: true, force: true });
});

test("a browser that answers late, still working, is waited for: its stderr's line", async (t) => {
  const run = testsClock(t);
  const dir = profileDir();
  const p = fakeChrome();
  // progress on its stderr, then the line, past the quiet wait from its start
  setTimeout(() => p.stderr.write("[0001] starting\n"), 100);
  setTimeout(() => p.stderr.write("[0002] still starting\n"), 200);
  setTimeout(() => p.stderr.write("\nDevTools listening on ws://127.0.0.1:4321/devtools/browser/abc\n"), 300);
  const ended = settled(devToolsUrl(p, dir, QUICK));
  await run(400);
  assert.deepEqual(await ended, { value: "ws://127.0.0.1:4321/devtools/browser/abc", at: 1_000_300 });
  rmSync(dir, { recursive: true, force: true });
});

test("a browser silent on its stderr, its profile growing, then its DevToolsActivePort: its URL from the file", async (t) => {
  const run = testsClock(t);
  const dir = profileDir();
  const p = fakeChrome();
  setTimeout(() => writeFileSync(join(dir, "Local State"), "{}"), 100);
  setTimeout(() => writeFileSync(join(dir, "First Run"), ""), 200);
  setTimeout(() => writeFileSync(join(dir, "DevToolsActivePort"), "5555\n/devtools/browser/def"), 300);
  const ended = settled(devToolsUrl(p, dir, QUICK));
  await run(400);
  const { value, at } = await ended;
  assert.equal(value, "ws://127.0.0.1:5555/devtools/browser/def");
  // read at the first poll after the file came, past the quiet wait from the start
  assert.ok(at - 1_000_000 > QUICK.quiet && at - 1_000_000 <= 300 + QUICK.poll, `${String(at - 1_000_000)} ms`);
  rmSync(dir, { recursive: true, force: true });
});

test("a browser that exits at its start fails at once, its exit code and its stderr said", async () => {
  const dir = profileDir();
  const p = fakeChrome();
  setTimeout(() => {
    p.stderr.write("[0003] cannot open the profile\n");
    setTimeout(() => p.exit(21), 10);
  }, 20);
  const t = Date.now();
  await assert.rejects(devToolsUrl(p, dir, { ...QUICK, quiet: 5000 }), (e) => {
    assert.match(e.message, /^Chrome exited \(21\) at its start:\n\[0003\] cannot open the profile/);
    assert.equal(e.exited, true);
    return true;
  });
  assert.ok(Date.now() - t < 1000);
  rmSync(dir, { recursive: true, force: true });
});

test("a browser whose process never starts fails at once, its error said", async () => {
  const dir = profileDir();
  const p = fakeChrome();
  setTimeout(() => p.emit("error", Object.assign(new Error("spawn EACCES"), { code: "EACCES" })), 20);
  const t = Date.now();
  await assert.rejects(devToolsUrl(p, dir, { ...QUICK, quiet: 5000 }), /^Error: Chrome did not start: spawn EACCES/);
  assert.ok(Date.now() - t < 1000);
  rmSync(dir, { recursive: true, force: true });
});

test("a start that never answers is ended and tried once more in a fresh profile; the second answers", async (t) => {
  const run = testsClock(t);
  const first = profileDir();
  const procs = [];
  const killed = [];
  const dirs = [];
  const ended = settled(
    startChrome(
      (d) => {
        dirs.push(d);
        const p = fakeChrome();
        procs.push(p);
        // the second start answers
        if (procs.length === 2)
          setTimeout(() => p.stderr.write("DevTools listening on ws://127.0.0.1:7/devtools/browser/x\n"), 30);
        return p;
      },
      { dir: first, fresh: profileDir, wait: QUICK, kill: (p) => killed.push(p) },
    ),
  );
  await run(600);
  const r = (await ended).value;
  assert.equal(r.url, "ws://127.0.0.1:7/devtools/browser/x");
  assert.deepEqual(killed, [procs[0]]);
  assert.equal(dirs.length, 2);
  assert.notEqual(dirs[1], dirs[0]);
  assert.equal(r.dir, dirs[1]);
  // the first profile removed
  assert.equal(existsSync(first), false);
  rmSync(dirs[1], { recursive: true, force: true });
});

test("a start that never answers twice fails with its own error, both browsers ended", async () => {
  const killed = [];
  const dirs = [];
  await assert.rejects(
    startChrome(
      (d) => {
        dirs.push(d);
        return fakeChrome();
      },
      { dir: profileDir(), fresh: profileDir, wait: QUICK, kill: (p) => killed.push(p) },
    ),
    /^Error: Chrome start: no DevTools URL in \d+ s .*\(retried once\)/,
  );
  assert.equal(killed.length, 2);
  for (const d of dirs) rmSync(d, { recursive: true, force: true });
});

test("a start whose browser exits is said at once, never retried", async (t) => {
  const run = testsClock(t);
  const starts = [];
  const ended = settled(
    startChrome(
      (d) => {
        starts.push(d);
        const p = fakeChrome();
        setTimeout(() => p.exit(1), 20);
        return p;
      },
      { dir: profileDir(), fresh: profileDir, wait: QUICK, kill: () => {} },
    ),
  );
  await run(400);
  assert.match(String((await ended).error), /^Error: Chrome exited \(1\) at its start/);
  assert.equal(starts.length, 1);
  for (const d of starts) rmSync(d, { recursive: true, force: true });
});

test("a reused profile's stale DevToolsActivePort is not taken for this start's", async (t) => {
  const run = testsClock(t);
  const dir = profileDir();
  writeFileSync(join(dir, "DevToolsActivePort"), "1111\n/devtools/browser/old");
  const ended = settled(
    startChrome(
      () => {
        const p = fakeChrome();
        setTimeout(() => writeFileSync(join(dir, "DevToolsActivePort"), "2222\n/devtools/browser/new"), 60);
        return p;
      },
      { dir, wait: QUICK, kill: () => {} },
    ),
  );
  await run(400);
  assert.equal((await ended).value.url, "ws://127.0.0.1:2222/devtools/browser/new");
  rmSync(dir, { recursive: true, force: true });
});

// — a suite's web view's switches (`webViewArgs`) —

test("a web view's switches: its DevTools, a mouse, an unlimited frame clock, and nothing asked off this machine", () => {
  assert.equal(
    webViewArgs(9222),
    [
      "--remote-debugging-port=9222",
      "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2",
      "--disable-background-networking",
      "--disable-component-update",
      "--disable-frame-rate-limit",
      "--mute-audio",
      "--disable-features=NetworkTimeServiceQuerying",
      '"--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost, EXCLUDE ::1"',
    ].join(" "),
  );
});

test("a web view's switches merged with those its environment already gave it", () => {
  const had =
    '--log-net-log=D:/n.json --disable-features=A,B "--host-resolver-rules=MAP x 127.0.0.1" --remote-debugging-port=1 --disable-component-update --disable-frame-rate-limit';
  const out = webViewArgs(9222, had);
  // one port, ours; one feature switch, theirs with ours; their host rules first, then ours; the rest kept once
  assert.equal(out.match(/--remote-debugging-port=/g).length, 1);
  assert.match(out, /--remote-debugging-port=9222 /);
  assert.equal(out.match(/--disable-features=/g).length, 1);
  assert.match(out, /--disable-features=NetworkTimeServiceQuerying,A,B /);
  assert.match(
    out,
    /"--host-resolver-rules=MAP x 127\.0\.0\.1, MAP \* ~NOTFOUND, EXCLUDE 127\.0\.0\.1, EXCLUDE localhost, EXCLUDE ::1"/,
  );
  assert.equal(out.match(/--disable-component-update/g).length, 1);
  assert.equal(out.match(/--disable-frame-rate-limit/g).length, 1);
  assert.match(out, / --log-net-log=D:\/n\.json$/);
});

// — a browser's close (`closeBrowser`), over a fake browser of the test's own —

/// Closes `proc` with a profile folder of the test's own and a recording kill; returns the record, the processes killed
/// and whether the folder is gone.
async function closing(proc, { ask = async () => {}, exitMs = 1000 } = {}) {
  const dir = profileDir();
  writeFileSync(join(dir, "Local State"), "{}");
  const ended = [];
  const r = await closeBrowser({
    ask,
    proc,
    exitMs,
    kill: (p) => {
      ended.push(p);
      // the process tree ended: its exit comes
      setTimeout(() => p.exit(1), 10);
    },
    remove: () => {
      rmSync(dir, { recursive: true, force: true });
      return true;
    },
  });
  return { r, ended, gone: !existsSync(dir) };
}

test("a closed browser that exits at once is waited for no longer, and its profile removed", async () => {
  const p = fakeChrome();
  const other = fakeChrome();
  const { r, ended, gone } = await closing(p, { ask: async () => p.exit(0) });
  assert.equal(r.exit, "exited");
  assert.ok(r.answered_ms !== null && r.exit_ms < 500);
  assert.deepEqual(ended, []);
  assert.equal(r.removed, true);
  assert.ok(gone);
  assert.equal(other.exitCode, null, "no other process touched");
});

test("a closed browser that exits late, within the wait, is waited for", async (t) => {
  const run = testsClock(t);
  const p = fakeChrome();
  // it exits 200 ms after it is asked to close
  const closed = closing(p, {
    ask: async () => {
      setTimeout(() => p.exit(0), 200);
    },
  });
  await run(400);
  const { r, ended, gone } = await closed;
  assert.equal(r.exit, "exited");
  assert.equal(r.answered_ms + r.exit_ms, 200, "from the ask to the exit");
  assert.deepEqual(ended, []);
  assert.ok(gone);
});

test("a closed browser that never exits is ended by its PID, it alone, then its profile removed", async () => {
  const p = fakeChrome();
  const other = fakeChrome();
  const t = Date.now();
  const { r, ended, gone } = await closing(p, { exitMs: 150 });
  assert.equal(r.exit, "ended");
  assert.deepEqual(ended, [p], "the harness's own child alone");
  assert.equal(other.exitCode, null);
  assert.ok(Date.now() - t < 2000);
  assert.equal(r.removed, true);
  assert.ok(gone);
});

test("a browser that does not answer its close is still waited for, then ended", async () => {
  const p = fakeChrome();
  const { r, ended, gone } = await closing(p, {
    ask: async () => {
      throw new Error("Browser.close: the browser's DevTools connection closed");
    },
    exitMs: 100,
  });
  assert.equal(r.answered_ms, null);
  assert.match(r.unanswered, /connection closed/);
  assert.equal(r.exit, "ended");
  assert.deepEqual(ended, [p]);
  assert.ok(gone);
});

// — a page's workers at their start (`openPage`, `workerStart`), over a browser of the test's own —

/// A fake browser under `openPage`: each call is answered at once (a tab, its session `P`, or nothing), except those
/// `refused` (`method@session`), which fail in the browser's words, and those `silent`, never answered. Every call is
/// kept in order with its session.
function workerBrowser({ refused = [], silent = [] } = {}) {
  const cdp = new Cdp("ws://unused");
  const sent = [];
  cdp.ws = {
    send: (text) => {
      const m = JSON.parse(text);
      sent.push(m);
      const name = `${m.method}@${m.sessionId ?? ""}`;
      if (silent.includes(name)) return;
      const result =
        m.method === "Target.createTarget"
          ? { targetId: "T" }
          : m.method === "Target.attachToTarget"
            ? { sessionId: "P" }
            : {};
      queueMicrotask(() => {
        cdp.dispatch(
          refused.includes(name) ? { id: m.id, error: { message: "the test's refusal" } } : { id: m.id, result },
        );
      });
    },
    close: () => {},
  };
  /// Attaches a worker of `parent` (a session) as `session`, held at its start as Chrome holds one when asked.
  const attach = (session, parent = "P") => {
    cdp.dispatch({
      method: "Target.attachedToTarget",
      sessionId: parent,
      params: {
        sessionId: session,
        targetInfo: { type: "worker", url: `http://127.0.0.1/${session}.mjs` },
        waitingForDebugger: true,
      },
    });
  };
  /// The calls made in `session`, in order (an auto-attach with whether it holds workers at their start).
  const calls = (session) =>
    sent
      .filter((m) => m.sessionId === session)
      .map((m) =>
        m.method === "Target.setAutoAttach" ? `${m.method}(${String(m.params.waitForDebuggerOnStart)})` : m.method,
      );
  return { cdp, attach, calls };
}

/// The call that lets a held worker run.
const GO = "Runtime.runIfWaitingForDebugger";

/// A driver's watch of a worker at its start, like the xlat-web check's: its network and log turned on, each within `ms`.
const watched = (cdp, ms) => (s) =>
  Promise.all(["Network.enable", "Log.enable"].map((m) => cdp.send(m, {}, s, { deadline: ms })));

test("a page's workers run as soon as they are attached, as every scene has them: never held, let run at once", async () => {
  const w = workerBrowser();
  await openPage(w.cdp, "http://127.0.0.1/");
  assert.deepEqual(
    w.calls("P").filter((c) => c.startsWith("Target.setAutoAttach")),
    ["Target.setAutoAttach(false)"],
  );
  w.attach("W1");
  // in the attach's own turn: nothing is awaited before the worker runs
  assert.deepEqual(w.calls("W1"), ["Runtime.enable", "Target.setAutoAttach(false)", GO]);
  w.attach("W2", "W1");
  assert.deepEqual(w.calls("W2"), ["Runtime.enable", "Target.setAutoAttach(false)", GO]);
});

test("a page's workers are its own and theirs, not another page's open beside it, and none that has ended", async () => {
  const w = workerBrowser();
  const page = await openPage(w.cdp, "http://127.0.0.1/");
  const sessions = () => page.workers().map((x) => x.session);
  w.attach("W1");
  w.attach("W2", "W1");
  // another page over the same connection, attached to (its event names no session), and its workers
  w.cdp.dispatch({ method: "Target.attachedToTarget", params: { sessionId: "R", targetInfo: { type: "page" } } });
  w.attach("R1", "R");
  assert.deepEqual(sessions(), ["W1", "W2"]);
  // another page's workers run and are heard all the same
  assert.deepEqual(w.calls("R1"), ["Runtime.enable", "Target.setAutoAttach(false)", GO]);
  w.cdp.dispatch({ method: "Target.detachedFromTarget", sessionId: "P", params: { sessionId: "W1" } });
  assert.deepEqual(sessions(), ["W2"]);
});

test("a worker held at its start (`workerStart`) runs once its hook has watched it, its own worker the same", async () => {
  const w = workerBrowser();
  const started = [];
  const watch = watched(w.cdp, 500);
  const workerStart = async (s, t) => {
    started.push(`${s} ${String(t.url)}`);
    await watch(s);
  };
  await openPage(w.cdp, "http://127.0.0.1/", () => {}, { workerStart });
  assert.deepEqual(
    w.calls("P").filter((c) => c.startsWith("Target.setAutoAttach")),
    ["Target.setAutoAttach(true)"],
  );
  w.attach("W1");
  assert.deepEqual(
    w.calls("W1"),
    ["Runtime.enable", "Target.setAutoAttach(true)"],
    "held: not let run before its hook",
  );
  await until(() => w.calls("W1").includes(GO) || null, 2000, "W1 let run");
  assert.deepEqual(w.calls("W1"), ["Runtime.enable", "Target.setAutoAttach(true)", "Network.enable", "Log.enable", GO]);
  w.attach("W2", "W1");
  await until(() => w.calls("W2").includes(GO) || null, 2000, "W2 let run");
  assert.deepEqual(w.calls("W2"), ["Runtime.enable", "Target.setAutoAttach(true)", "Network.enable", "Log.enable", GO]);
  // this page's hook never sees another page's worker
  w.attach("X1", "Q");
  assert.deepEqual(w.calls("X1"), ["Runtime.enable", "Target.setAutoAttach(false)", GO]);
  assert.deepEqual(started, ["W1 http://127.0.0.1/W1.mjs", "W2 http://127.0.0.1/W2.mjs"]);
});

test("a held worker whose Network.enable fails runs all the same, the failure said in words", async () => {
  const w = workerBrowser({ refused: ["Network.enable@W1"] });
  const said = [];
  await openPage(w.cdp, "http://127.0.0.1/", (l) => said.push(l), { workerStart: watched(w.cdp, 500) });
  w.attach("W1");
  await until(() => w.calls("W1").includes(GO) || null, 2000, "W1 let run");
  assert.match(
    said.join("\n"),
    /^a worker held at its start \(worker http:\/\/127\.0\.0\.1\/W1\.mjs\) let run unwatched: Network\.enable: the test's refusal$/m,
  );
});

test("a held worker whose Log.enable never answers is let run at its bound, said so", async () => {
  const w = workerBrowser({ silent: ["Log.enable@W1"] });
  const said = [];
  await openPage(w.cdp, "http://127.0.0.1/", (l) => said.push(l), { workerStart: watched(w.cdp, 300) });
  const t0 = Date.now();
  w.attach("W1");
  await until(() => w.calls("W1").includes(GO) || null, 2000, "W1 let run");
  const ms = Date.now() - t0;
  assert.ok(ms >= 250 && ms < 1500, `let run ${String(ms)} ms after its attach (its bound 300 ms)`);
  assert.match(
    said.join("\n"),
    /^a worker held at its start \(worker http:\/\/127\.0\.0\.1\/W1\.mjs\) let run unwatched: Log\.enable/m,
  );
});

// --- a page that takes no touch (`openPage`'s guard), in a real Chrome: skipped where there is none -----------------

/// A server of the test's own with two addresses (`/a`, `/b`), each a page as tall as the window.
async function twoPages() {
  const srv = createServer((req, res) => {
    res.writeHead(200, { "content-type": "text/html" });
    res.end(
      `<!doctype html><meta name=viewport content="width=device-width"><body style="margin:0;height:100vh">${req.url}`,
    );
  });
  await new Promise((ok) => srv.listen(0, "127.0.0.1", ok));
  return { base: `http://127.0.0.1:${String(srv.address().port)}`, close: () => srv.close() };
}

/// A fresh browser with a phone-sized window at `url` and touch emulated; returns the page and the browser.
async function phonePage(url) {
  const b = await launch({});
  const p = await openPage(b.cdp, url);
  await p.send("Emulation.setDeviceMetricsOverride", { width: 430, height: 932, deviceScaleFactor: 3, mobile: true });
  await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  return { b, p };
}

/// Waits until the page at `url` has loaded (its touches' count there).
async function loadedAt(p, url) {
  const end = Date.now() + 10_000;
  while (!(await p.eval(`location.href === ${JSON.stringify(url)} && typeof window.__ngfxeTouches === "number"`))) {
    if (Date.now() > end) throw new Error(`${url} not loaded`);
    await sleep(50);
  }
}

const tapAt = async (p) => {
  await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: 215, y: 466, id: 0 }] });
  await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
};

const noChrome = findChrome() ? false : "no Chrome on this host";

test(
  "a page that takes touches: the first touch after each navigation reaches it, and nothing is said",
  { skip: noChrome },
  async () => {
    const s = await twoPages();
    const { b, p } = await phonePage(`${s.base}/a`);
    try {
      await loadedAt(p, `${s.base}/a`);
      await tapAt(p);
      await p.send("Page.navigate", { url: `${s.base}/b` });
      await loadedAt(p, `${s.base}/b`);
      await tapAt(p);
      assert.equal(await p.eval("window.__ngfxeTouches"), 1);
    } finally {
      await b.close();
      s.close();
    }
  },
);

test(
  "a page made to take none: its first touch fails, naming it and the address the tab came from",
  { skip: noChrome },
  async () => {
    const s = await twoPages();
    const { b, p } = await phonePage(`${s.base}/a`);
    try {
      await loadedAt(p, `${s.base}/a`);
      await p.send("Page.navigate", { url: `${s.base}/b` });
      await loadedAt(p, `${s.base}/b`);
      await p.send("Input.setIgnoreInputEvents", { ignore: true });
      await assert.rejects(tapAt(p), (e) => {
        assert.match(
          e.message,
          new RegExp(`the page takes no touch: ${s.base}/b \\(after the navigation from ${s.base}/a;`),
        );
        return true;
      });
    } finally {
      await b.close();
      s.close();
    }
  },
);

test(
  "a pinch, then a navigation to another address: the page there takes no touch, and the guard says so",
  { skip: noChrome },
  async () => {
    const s = await twoPages();
    const { b, p } = await phonePage(`${s.base}/a`);
    try {
      await loadedAt(p, `${s.base}/a`);
      const two = (h) => [
        { x: 215, y: 466 - h, id: 0 },
        { x: 215, y: 466 + h, id: 1 },
      ];
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [two(30)[0]] });
      await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: two(30) });
      for (let i = 1; i <= 6; i++)
        await p.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: two(30 + 8 * i) });
      await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
      assert.ok((await p.eval("window.__ngfxeTouches")) >= 1, "the pinch reached the first page");
      await p.send("Page.navigate", { url: `${s.base}/b` });
      await loadedAt(p, `${s.base}/b`);
      await assert.rejects(tapAt(p), /the page takes no touch: .*\/b \(after the navigation from .*\/a;/);
    } finally {
      await b.close();
      s.close();
    }
  },
);

// --- what a page saves, in a real Chrome: skipped where there is none ---------------------------------------------------

test("a file that a page saves lies in the browser's own profile and goes with it", { skip: noChrome }, async () => {
  const s = await twoPages();
  const b = await launch({});
  const file = join(b.profile, "downloads", "a.txt");
  try {
    const p = await openPage(b.cdp, `${s.base}/a`);
    await p.eval(`(() => {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob(["saved"]));
      a.download = "a.txt";
      a.click();
    })()`);
    await until(() => existsSync(file) && readFileSync(file, "utf8") === "saved", 10_000, "the page's file");
  } finally {
    await b.close();
    s.close();
  }
  assert.ok(!existsSync(file));
});
