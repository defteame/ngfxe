// SPDX-License-Identifier: MPL-2.0
// One copy of the desktop app for each data folder (`src/emulator/apps/ngfxe-desktop/src/one_copy.rs`), with the real
// program started again as a person starts it: beside an open window, a minimised one, one that hangs for a moment or
// for good, a copy that is still closing, and one that was killed; and over another data folder. Each start must come to
// a window or to words. The program is the test host's build, whose words go to stderr instead of a message box and
// which hangs, ends slowly and minimises on request (`src/test_host.rs`). One JSON line of findings; exit 0 when every
// check held.
//
//   node test/desktop-one-copy.mjs --exe PATH --data DIR --other DIR --image FILE [--port P] [--other-port P]
//
// `--data` and `--other` are two empty data folders, `--image` any file (it is never read).
import { attachPage, sleep, startWebView, until } from "../../../../../tools/browser/cdp.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt = null) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : dflt;
};
const [exe, data, other, image] = ["exe", "data", "other", "image"].map((n) => opt(n));
if (!exe || !data || !other || !image) {
  console.error("usage: node test/desktop-one-copy.mjs --exe PATH --data DIR --other DIR --image FILE [--port P]");
  process.exit(2);
}
const port = Number(opt("port", "9481"));
const otherPort = Number(opt("other-port", String(port + 1)));
const origin = "http://tauri.localhost";
/** The longest a start may take to come to a window or to words, beyond its own 10 s, on a busy host. */
const LATE_MS = 60000;

const checks = {};
const times = {};
const check = (name, ok, detail = undefined) => {
  checks[name] = detail === undefined || ok ? ok : { ok, detail };
  if (!ok) console.error(`desktop-one-copy: FAILED ${name}: ${JSON.stringify(detail ?? null)}`);
};
/** Every program started here, so none is left behind. */
const started = [];

/** The program started over `dir`, its web view's DevTools on `at`. */
function start(dir = data, at = port, more = []) {
  const s = startWebView(exe, ["--data", dir, ...more], { port: at });
  s.t0 = Date.now();
  s.code = null;
  s.exited.then((code) => {
    s.code = code ?? "ended from outside";
    s.ms = Date.now() - s.t0;
  });
  started.push(s);
  return s;
}

/** How a start that must end by itself ended: its code, its time and its words; code null where it still runs. */
async function ended(s, ms = LATE_MS) {
  await Promise.race([s.exited, sleep(ms)]);
  return { code: s.code, ms: s.ms ?? null, words: s.tail() };
}

/** The page of the copy `s`, its window up and answering. A page of a copy just gone is let go and asked for again. */
function page(s, at = port) {
  return until(
    async () => {
      if (s.code !== null) throw new Error(`the program ended (${s.code}): ${s.tail()}`);
      const p = await attachPage(at, origin, { ms: 5000 }).catch(() => null);
      if (!p) return null;
      if (await p.host({ peek: true }).catch(() => null)) return p;
      await p.close?.().catch(() => {});
      return null;
    },
    120000,
    "the window's page",
  );
}

const minimised = async (p) => (await p.host({ peek: true })).window.minimised;

try {
  let a = start();
  let p = await page(a);

  // beside an open window
  let r = await ended(start());
  check("a_second_start_ends_without_an_error", r.code === 0 && a.code === null, r);
  times.second_ms = r.ms;

  // beside a minimised one
  await p.host({ minimise: true });
  await until(() => minimised(p), 20000, "the window minimised");
  r = await ended(start());
  const back = await until(async () => !(await minimised(p)), 20000, "the window up again").catch(() => false);
  check("a_minimised_window_comes_up_again", r.code === 0 && back, r);

  // with an image: said, not swallowed
  r = await ended(start(data, port, [image]));
  check("an_image_not_started_is_said", r.code === 1 && r.words.includes("was not started"), r);

  // another data folder opens beside it
  const c = start(other, otherPort);
  const pc = await page(c, otherPort).catch((e) => ({ failed: String(e) }));
  check("another_data_folder_opens_beside_it", !pc.failed && a.code === null && c.code === null, pc.failed);
  if (!pc.failed) await pc.host({ close: true }).catch(() => {});
  await ended(c);

  // a window busy for a moment is waited for
  p.host({ hang: 4000 }).catch(() => {});
  await sleep(300);
  r = await ended(start());
  check("a_window_busy_for_a_moment_is_waited_for", r.code === 0 && a.code === null, r);

  // one that hangs: words
  p.host({ hang: 45000 }).catch(() => {});
  await sleep(300);
  r = await ended(start(), 40000);
  check("a_window_that_hangs_ends_in_words", r.code === 1 && r.words.includes("doesn't answer"), r);
  times.hang_ms = r.ms;

  // killed while it hangs, as from the Task Manager: the next start opens at once
  a.proc.kill();
  a = start();
  p = await page(a).catch((e) => ({ failed: String(e) }));
  check("a_start_right_after_a_killed_copy_opens", !p.failed && a.code === null, p.failed);
  times.page_after_kill_ms = Date.now() - a.t0;

  // just closing, as with a phone being saved: the next start waits and opens
  await p.host({ end_after: 5000 });
  await p.host({ close: true }).catch(() => {});
  await sleep(1000);
  check("the_closing_copy_still_runs", a.code === null, a.code);
  let next = start();
  const pn = await page(next).catch((e) => ({ failed: String(e) }));
  check("a_start_while_a_copy_closes_opens_after_it", !pn.failed && a.code === 0, pn.failed ?? a.code);
  a = next;
  p = pn;

  // closing for longer than a start waits: words
  await p.host({ end_after: 45000 });
  await p.host({ close: true }).catch(() => {});
  await sleep(1000);
  r = await ended(start(), 40000);
  check("a_copy_that_closes_too_long_ends_in_words", r.code === 1 && r.words.includes("saving your phone"), r);
  times.closing_ms = r.ms;
} catch (e) {
  check("the_run_went_through", false, String(e));
} finally {
  for (const s of started) if (s.code === null) s.proc.kill();
  await Promise.all(started.map((s) => Promise.race([s.exited, sleep(10000)])));
}
const ok = Object.values(checks).every((c) => c === true);
console.log(JSON.stringify({ test: "one-copy", ok, checks, times }));
process.exit(ok ? 0 : 1);
