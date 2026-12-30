// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's internet scenes: the internet through the page's relay (`internet`), a phone riding out a failing gateway
// (`relay-faults`), the opt-in counts (`counts`), a phone's own connection through the gateway's relay WebSocket
// (`relay`), the first run's journey through the gateway (`first-run`), and a page whose environment names a relay it
// cannot use (`internet-refused`). The pages, the die's phone, downloads and drops, the inspector, the screen waits and
// the log reads are the harness's (`h`: e2e.mjs's); the driving is drive.mjs's.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  answerStop,
  askImage,
  askStop,
  centre,
  choose,
  chooseSegment,
  click,
  clickSettled,
  configure,
  create,
  guestMs,
  guestWait,
  imageLists,
  listedOnce,
  newPhoneDialog,
  openSite,
  powerOn,
  restoreSnapshot,
  saveConfig,
  screen,
  sessionLog,
  setOption,
  state,
  stateWhen,
  step,
  stop,
  stopDialog,
  stopJudged,
  tapPhone,
  toModel,
  toReadyMade,
  transferEnd,
  typeInto,
  untilMachine,
} from "./drive.mjs";

/** The scenes, over the harness's `h`. */
export function netScenes({
  page,
  importDie,
  downloads,
  dragAndDrop,
  inspector,
  opt,
  regionHash,
  requestLog,
  stillScreen,
  url,
  withQuery,
  xlatLines,
}) {
  /** `internet`: the internet through the page's relay, on RM-37 04.40. With `--content served`, *Convert pages* is set
   *  to *Off (bypass)* first and the status must say so; with `--through WORDS` the status must name where the pages
   *  came from (`ngfxe's gateway`, the page's `env.json` naming a gateway cross-origin). */
  async function test_internet() {
    const address = opt("--address", "wap.test");
    const content = opt("--content", "adapted");
    const through = opt("--through", null);
    const { b, p, errors, ready } = await page();
    const dir = process.env.NGFXE_TEST_TMP ?? tmpdir();
    const tag = address.replace(/[^a-z0-9.]/gi, "_");
    // each step's screen, kept for a person to look at when the test fails
    const snap = async (name) =>
      writeFileSync(join(dir, `ngfxe-internet-${tag}-${name}.png`), Buffer.from(await screen(p), "base64"));
    try {
      if (!ready.capabilities.includes("internet")) {
        throw new Error(`the core has no internet: ${JSON.stringify(ready.unavailable)}`);
      }
      await importDie(p);
      await configure(p);
      await setOption(p, "internet_host", true);
      // a page with a relay says where the traffic goes: ngfxe's gateway, never this computer
      const words = await p.eval(`(() => {
        const box = document.querySelector('[data-option="internet_host"]');
        const label = box === null ? null : document.querySelector('label[for="' + CSS.escape(box.id) + '"]');
        return {
          option: label?.textContent?.trim() ?? null,
          note: document.querySelector('[data-note="internet_host"]')?.textContent?.trim() ?? null,
        };
      })()`);
      await chooseSegment(p, "internet_content", content);
      await saveConfig(p);
      await powerOn(p);
      const { net, shot, still } = await openSite(p, address, snap);
      const png = join(dir, `ngfxe-internet-${tag}.png`);
      writeFileSync(png, Buffer.from(shot, "base64"));
      const ok =
        words.option === "Enable internet" &&
        (words.note ?? "").startsWith("Through ngfxe's gateway") &&
        !(words.note ?? "").includes("this computer") &&
        net.requests >= 1 &&
        net.octets > 0 &&
        net.last_error === null &&
        net.as_served === (content === "served") &&
        (through === null || net.through === through) &&
        still &&
        errors.length === 0;
      return { ok, content, words, internet: net, screen: png, errors };
    } catch (e) {
      await snap("failed").catch(() => {});
      const s = await state(p).catch(() => null);
      throw new Error(`${e.message}; the internet: ${JSON.stringify(s?.internet ?? null)}`, { cause: e });
    } finally {
      await b.close();
    }
  }

  /** A stand-in for the site's gateway (`relay-faults`) on `port` (the page's `env.json` names it), in front of the
   *  real one at `upstream`. It passes the gateway's answers or, as `mode` says, drops every connection unanswered (a
   *  gateway down: no answer a page can read), and answers the next POSTs with the refusals queued in `faults`
   *  (`{ status, retryAfter, words }`) as the gateway words them (CORS for the page's origin, `Retry-After` exposed).
   *  `seen`: each request's method, path and what it got. Refuses to run when its port does not bind. */
  async function relayStandIn(port, upstream) {
    const { createServer, request } = await import("node:http");
    const up = new URL(upstream);
    const seen = [];
    const faults = [];
    const state = { mode: "drop" };
    const hop = new Set(["connection", "keep-alive", "transfer-encoding"]);
    const server = createServer((req, res) => {
      const path = (req.url ?? "").split("?")[0];
      const body = [];
      req.on("data", (c) => body.push(c));
      req.on("end", () => {
        if (state.mode === "drop") {
          seen.push({ method: req.method, path, got: "dropped" });
          req.socket.destroy();
          return;
        }
        const fault = req.method === "POST" ? faults.shift() : undefined;
        if (fault !== undefined) {
          seen.push({ method: req.method, path, got: fault.status });
          res.writeHead(fault.status, {
            "Content-Type": "text/plain; charset=utf-8",
            "Retry-After": String(fault.retryAfter),
            "Cache-Control": "no-store",
            Vary: "Origin",
            "Access-Control-Allow-Origin": req.headers.origin ?? "",
            "Access-Control-Allow-Credentials": "true",
            "Access-Control-Expose-Headers": "Retry-After",
            Connection: "close",
          });
          res.end(fault.words);
          return;
        }
        const out = request(
          {
            host: up.hostname,
            port: up.port,
            method: req.method,
            path: req.url,
            headers: { ...req.headers, host: up.host },
          },
          (ur) => {
            seen.push({ method: req.method, path, got: ur.statusCode });
            const headers = Object.fromEntries(Object.entries(ur.headers).filter(([k]) => !hop.has(k)));
            res.writeHead(ur.statusCode ?? 502, headers);
            ur.pipe(res);
          },
        );
        out.on("error", () => res.destroy());
        out.end(Buffer.concat(body));
      });
    });
    await new Promise((ok, fail) => {
      server.once("error", fail);
      server.listen(Number(port), "127.0.0.1", ok);
    });
    return { seen, faults, state, close: () => server.close() };
  }

  /** `relay-faults`: the phone rides out a failing gateway, on RM-37 04.40. */
  async function test_relay_faults() {
    const address = opt("--address", "wap.test");
    const port = opt("--stand-in");
    const upstream = opt("--upstream");
    if (!port || !upstream) throw new Error("relay-faults needs --stand-in PORT --upstream ORIGIN");
    const standIn = await relayStandIn(port, upstream);
    const dir = process.env.NGFXE_TEST_TMP ?? tmpdir();
    // what the page showed as it went: the states, the status bar's item, the toasts
    const states = [];
    const items = [];
    const toasts = new Set();
    let watching = true;
    let p = null;
    const look = async () => {
      while (watching) {
        if (p !== null) {
          const s = await state(p).catch(() => null);
          const h = s?.gateway?.health.state;
          if (h !== undefined && states.at(-1) !== h) states.push(h);
          const seen = await p
            .eval(
              `({ item: document.querySelector("[data-relay]")?.getAttribute("data-relay") ?? null,
                  toasts: [...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent ?? "") })`,
            )
            .catch(() => null);
          if (seen?.item != null && items.at(-1) !== seen.item) items.push(seen.item);
          for (const t of seen?.toasts ?? []) toasts.add(t);
        }
        await sleep(200);
      }
    };
    const watcher = look();
    const opened = await page();
    const { b, errors, ready } = opened;
    p = opened.p;
    const snap = async (name) =>
      writeFileSync(join(dir, `ngfxe-relay-faults-${name}.png`), Buffer.from(await screen(p), "base64"));
    try {
      // the start: an unanswered gateway never holds it; the internet offered, the way shown unavailable
      if (!ready.capabilities.includes("internet")) {
        throw new Error(`the core has no internet: ${JSON.stringify(ready.unavailable)}`);
      }
      await stateWhen(p, (s) => s.gateway?.health.state === "unavailable", 60000, "the way said unavailable");
      await importDie(p);
      await configure(p);
      await setOption(p, "internet_host", true);
      await chooseSegment(p, "internet_content", "adapted");
      await saveConfig(p);
      const booted = await powerOn(p);
      let offline = null;
      let online = null;
      let mark = 0;
      let offlineShown = false;
      const { net, still } = await openSite(p, address, snap, async () => {
        // the phone ran through it
        const steps = (await state(p)).phone.steps;
        // the page offline, shown; then the stand-in passes and refuses the next requests once each before the
        // gateway's own answer; online again, the way asked at once
        await p.send("Network.enable", {});
        await p.send("Network.emulateNetworkConditions", {
          offline: true,
          latency: 0,
          downloadThroughput: -1,
          uploadThroughput: -1,
        });
        offline = await stateWhen(p, (s) => s.gateway?.health.state === "offline", 30000, "the way said offline");
        await until(
          async () =>
            (await p.eval(`document.querySelector("[data-relay]")?.getAttribute("data-relay")`)) === "offline",
          10000,
          "the status bar saying offline",
        );
        // the person told as it went offline: the warning's toast while it lasts (the internet's *back* takes its
        // place, under its id, once it works again)
        await until(
          async () => {
            const now = await p.eval(
              `[...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent ?? "")`,
            );
            for (const t of now) toasts.add(t);
            return now.some((t) => t.includes("Offline: no internet")) || null;
          },
          10000,
          "the offline warning's toast",
        );
        offlineShown = true;
        mark = standIn.seen.length;
        standIn.state.mode = "pass";
        standIn.faults.push(
          { status: 503, retryAfter: 1, words: "the gateway is busy\n" },
          { status: 429, retryAfter: 3, words: "Busy: too many pages asked from this address; try again in 3 s" },
        );
        await p.send("Network.emulateNetworkConditions", {
          offline: false,
          latency: 0,
          downloadThroughput: -1,
          uploadThroughput: -1,
        });
        online = await stateWhen(p, (s) => s.gateway?.health.state === "working", 30000, "the way working again");
        online = { ...online, ranOn: online.phone.steps > steps && steps > booted.phone.steps };
      });
      await snap("page");
      const end = await stateWhen(p, (s) => s.gateway?.health.state === "working", 30000, "the way working after");
      const posts = standIn.seen
        .slice(mark)
        .filter((x) => x.method === "POST")
        .map((x) => x.got);
      const shown = await p.eval(`!!document.querySelector("[data-relay]")`);
      const checks = {
        started_unavailable: states[0] === "unavailable" && standIn.seen.some((x) => x.got === "dropped"),
        ran_on: online?.ranOn === true,
        offline_said: offline !== null && offlineShown,
        // a toast on entering the state the person can act on, and the internet back after it
        told:
          [...toasts].some((t) => t.includes("Offline: no internet")) && [...toasts].some((t) => t.includes("is back")),
        busy_shown: states.includes("busy") && items.includes("busy"),
        refused_then_answered: posts[0] === 503 && posts[1] === 429 && posts.includes(200),
        page_came: net.requests >= 1 && net.octets > 0 && still,
        no_error_left: end.internet?.last_error === null,
        working_after: end.gateway.health.state === "working" && !shown,
      };
      return {
        ok: Object.values(checks).every(Boolean) && errors.length === 0,
        checks,
        states,
        items,
        toasts: [...toasts],
        posts,
        internet: end.internet,
        errors,
      };
    } catch (e) {
      await snap("failed").catch(() => {});
      const s = await state(p).catch(() => null);
      const said = `the way: ${JSON.stringify(s?.gateway ?? null)}, states ${JSON.stringify(states)}`;
      throw new Error(`${e.message}; ${said}, the stand-in ${JSON.stringify(standIn.seen.slice(-12))}`, { cause: e });
    } finally {
      watching = false;
      await watcher;
      await b.close();
      standIn.close();
    }
  }

  /** `counts`: a recorder on `port` (the page's `env.json` names it) in front of the local gateway at `upstream`,
   *  passing everything and keeping each `POST /api/counts/v1`'s body, type and the gateway's answer. Refuses to run
   *  when its port does not bind. */
  async function countsRecorder(port, upstream) {
    const { createServer, request } = await import("node:http");
    const up = new URL(upstream);
    const counts = [];
    const hop = new Set(["connection", "keep-alive", "transfer-encoding"]);
    const server = createServer((req, res) => {
      const path = (req.url ?? "").split("?")[0];
      const body = [];
      req.on("data", (c) => body.push(c));
      req.on("end", () => {
        const sent = Buffer.concat(body);
        const out = request(
          {
            host: up.hostname,
            port: up.port,
            method: req.method,
            path: req.url,
            headers: { ...req.headers, host: up.host },
          },
          (ur) => {
            if (req.method === "POST" && path === "/api/counts/v1") {
              counts.push({
                type: req.headers["content-type"] ?? null,
                body: sent.toString("utf8"),
                status: ur.statusCode,
              });
            }
            const headers = Object.fromEntries(Object.entries(ur.headers).filter(([k]) => !hop.has(k)));
            res.writeHead(ur.statusCode ?? 502, headers);
            ur.pipe(res);
          },
        );
        out.on("error", () => res.destroy());
        out.end(sent);
      });
    });
    await new Promise((ok, fail) => {
      server.once("error", fail);
      server.listen(Number(port), "127.0.0.1", ok);
    });
    return { counts, close: () => server.close() };
  }

  /** The page hidden for a moment, as a tab put behind another is (its `visibilitychange`), then shown again. */
  async function hideAndShow(p) {
    const as = (v) =>
      `(() => { Object.defineProperty(document, "visibilityState", { value: ${JSON.stringify(v)}, configurable: true }); document.dispatchEvent(new Event("visibilitychange")); })()`;
    await p.eval(as("hidden"));
    await sleep(300);
    await p.eval(as("visible"));
  }

  /** `counts`: the app's opt-in counts, on RM-37 04.40. */
  async function test_counts() {
    const port = opt("--stand-in");
    const upstream = opt("--upstream");
    if (!port || !upstream) throw new Error("counts needs --stand-in PORT --upstream ORIGIN");
    const rec = await countsRecorder(port, upstream);
    const { b, p, errors } = await page();
    try {
      // off by default: a phone run, the page hidden: nothing sent
      const menu = async () => {
        await click(p, '[aria-label="Settings"]', "");
        return until(
          () => p.eval(`document.querySelector('[data-setting="counts"]')?.getAttribute("aria-checked") ?? null`),
          10000,
          "the settings menu's counts",
        );
      };
      const offAtFirst = await menu();
      await p.send("Input.dispatchKeyEvent", {
        type: "keyDown",
        key: "Escape",
        code: "Escape",
        windowsVirtualKeyCode: 27,
      });
      await p.send("Input.dispatchKeyEvent", {
        type: "keyUp",
        key: "Escape",
        code: "Escape",
        windowsVirtualKeyCode: 27,
      });
      await importDie(p);
      await powerOn(p);
      await sleep(3000);
      await hideAndShow(p);
      await sleep(2000);
      const whileOff = rec.counts.length;
      // turned on in the settings menu: a phone started again, run a few seconds, the page hidden: one report
      await menu();
      await click(p, '[data-setting="counts"]', "");
      const on = await until(
        () => p.eval(`document.querySelector('[data-setting="counts"]')?.getAttribute("aria-checked") === "true"`),
        10000,
        "the counts on",
      );
      await p.send("Input.dispatchKeyEvent", {
        type: "keyDown",
        key: "Escape",
        code: "Escape",
        windowsVirtualKeyCode: 27,
      });
      await p.send("Input.dispatchKeyEvent", {
        type: "keyUp",
        key: "Escape",
        code: "Escape",
        windowsVirtualKeyCode: 27,
      });
      await stop(p);
      await powerOn(p);
      await sleep(4000);
      await hideAndShow(p);
      const sent = await until(() => rec.counts[0] ?? null, 20000, "the counts sent");
      const report = JSON.parse(sent.body);
      const sum = (o) => Object.values(o ?? {}).reduce((a, n) => a + n, 0);
      const keys = Object.keys(report).sort();
      const checks = {
        off_by_default: offAtFirst === "false" && whileOff === 0,
        turned_on: on === true,
        as_text: (sent.type ?? "").startsWith("text/plain"),
        taken: sent.status === 204,
        // numbers only, every key the gateway's
        shape:
          report.wire === 1 &&
          report.period_s >= 1 &&
          keys.every((k) => ["wire", "period_s", "speed", "failures", "phones", "dsp"].includes(k)) &&
          sum(report.speed) >= 2 &&
          sum(report.phones) === 1 &&
          sum(report.dsp) === 1,
        once: rec.counts.length === 1,
      };
      return { ok: Object.values(checks).every(Boolean) && errors.length === 0, checks, report, sent, errors };
    } finally {
      await b.close();
      rec.close();
    }
  }

  /** Every place the relay of the gateway at `origin` has for this address, taken by sockets of the test's own; one the
   *  gateway closes is opened again. `giveBack` closes one, `close` all. */
  async function relayTaken(origin) {
    const { connect } = await import("node:net");
    const gw = new URL(origin);
    const held = new Set();
    let keeping = true;
    const open = () =>
      new Promise((ok) => {
        const s = connect(Number(gw.port), gw.hostname);
        s.on("error", () => {});
        s.on("close", () => {
          ok(0);
          if (held.delete(s) && keeping) void open();
        });
        s.once("data", (b) => {
          const status = Number(b.toString("latin1").split(" ")[1]);
          if (status === 101) held.add(s.resume());
          else s.destroy();
          ok(status);
        });
        s.write(
          [
            "GET /api/relay/v1 HTTP/1.1",
            `Host: ${gw.host}`,
            `Origin: ${new URL(url).origin}`,
            "Upgrade: websocket",
            "Connection: Upgrade",
            "Sec-WebSocket-Version: 13",
            `Sec-WebSocket-Key: ${Buffer.alloc(16, held.size).toString("base64")}`,
            "Sec-WebSocket-Protocol: ngfxe-relay.1",
            "",
            "",
          ].join("\r\n"),
        );
      });
    let status = 101;
    while (status === 101) status = await open();
    if (status !== 429 || held.size === 0) throw new Error(`the relay's places: ${held.size} taken, then ${status}`);
    const giveBack = () => {
      keeping = false;
      [...held][0]?.destroy();
    };
    const close = () => {
      keeping = false;
      for (const s of held) s.destroy();
    };
    return { giveBack, close };
  }

  /** A Java app's own connections through the page's gateway (`relay`): its internet route and its relay WebSocket, on
   *  the 3220 (`--walk rh37`, the default) or the 6220 (`--walk rh20`), walked as the native tests walk them
   *  (`internet_replay`'s `OWN_AP_SCRIPT` and `RELAY_SCRIPT`). The suite (`--jar`, listed under Games) is dropped on the
   *  phone and opened; each time it asks for network access the left key allows it, until the screen's `--region`
   *  (the form's title by default) hashes to one of `--answered` (a comma list). The caller checks the gateway's
   *  lines. With `--full ORIGIN` every place that gateway's relay has for this address is taken before the suite may
   *  connect: the page says the gateway busy, a place is given back three seconds later, and the same connection goes
   *  through (`busy`: the page's words). */
  async function test_relay() {
    const jar = opt("--jar");
    const answered = opt("--answered");
    if (!jar || !answered) return { ok: false, error: "relay needs --jar FILE and --answered HASH" };
    const walk = opt("--walk", "rh37");
    if (walk !== "rh37" && walk !== "rh20") return { ok: false, error: `relay: no walk for ${walk}` };
    const region = opt("--region", "0,0,128,12").split(",").map(Number);
    const wanted = answered.toUpperCase().split(",");
    const shots = opt("--shots");
    if (shots) mkdirSync(shots, { recursive: true });
    // the build's recorded DSP; `none` is the page's own default (the phone's own DSP code)
    const dsp = opt("--dsp", "hle");
    const { b, p, errors, ready } = await page({ dsp: dsp === "none" ? null : dsp });
    const dl = await downloads(b);
    const full = opt("--full");
    let taken = null;
    let shot = 0;
    const keep = async (what) => {
      if (shots) {
        writeFileSync(
          join(shots, `relay-${String(++shot).padStart(2, "0")}-${what}.png`),
          Buffer.from(await screen(p), "base64"),
        );
      }
    };
    const keys = async (name, n = 1, settle = 600) => {
      for (let i = 0; i < n; i++) await step(p, name, settle);
    };
    try {
      if (!ready.capabilities.includes("relay")) {
        throw new Error(`the core offers no relay: ${JSON.stringify(ready.unavailable)}`);
      }
      await importDie(p);
      await configure(p);
      for (const o of ["internet_host", "relay"]) await setOption(p, o, true);
      await saveConfig(p);
      await powerOn(p);
      // the page's toasts kept off the screen's box (the shots read the box as the page draws it)
      await p.eval(
        `document.head.insertAdjacentHTML("beforeend", "<style>[data-sonner-toaster], [data-sonner-toast] { display: none !important }</style>")`,
      );
      await p.eval(`document.querySelector("[data-phone-keys]").focus({ preventScroll: true })`);
      // the idle screen, then the operator's settings over the air as its network sends them after first registration
      // (the 3220's form: client provisioning with the network's PIN): the note, the details, saved
      await stillScreen(p, 3000, 300000);
      await keep("idle");
      // the note within 45 s of machine time from the start: left alone that long (the idle screen's wallpaper moves,
      // so no screen change tells the note came)
      await guestWait(p, await guestMs(p), 45000);
      await keep("note");
      if (walk === "rh20") await settingsAndSuite6220();
      else await settingsAndSuite3220();
      if (full) taken = await relayTaken(full);
      const said = taken === null ? null : busyThenFree(taken).catch((e) => e);
      const title = await allowedUntilAnswered();
      await keep("answered");
      const busy = await said;
      if (busy instanceof Error) throw busy;
      // the place found, nothing is shown of the gateway
      await until(() => p.eval(`document.querySelector("[data-relay]") === null`), 10000, "the gateway's item gone");
      return { ok: errors.length === 0, title, busy, errors };
    } finally {
      taken?.close();
      await b.close();
      dl.remove();
    }

    /** The page's words once it says the gateway busy; three seconds later one of the places taken is given back. */
    async function busyThenFree(places) {
      const words = await until(
        () =>
          p.eval(`(() => {
            const item = document.querySelector('[data-relay="busy"]');
            return item === null ? null : item.textContent?.trim() || item.getAttribute("aria-label");
          })()`),
        240000,
        "the page saying the gateway busy",
      );
      await keep("busy");
      await sleep(3000);
      places.giveBack();
      return words;
    }

    /** The 6220's note saved (Options › Save, the scenarios' welcome-rh20), the suite dropped, then Menu › Games ›
     *  its first entry › the suite › Open (`RELAY_SCRIPT`). */
    async function settingsAndSuite6220() {
      await keys("lsk", 1, 1500);
      await keys("down", 1, 1000);
      await keys("lsk", 1, 3000);
      await keep("saved");
      await stillScreen(p, 3000, 120000);
      await dropSuite();
      await keys("lsk", 1, 1500);
      await keys("down", 7);
      await keys("lsk", 1, 1500);
      await keys("lsk", 1, 1500);
      await keys("lsk", 1, 3000);
      await keep("suites");
      await keys("lsk", 1, 3000);
    }

    /** The 3220's note shown and saved, its clock set, the suite dropped, then Menu › Applications › Games › the suite,
     *  opened (`OWN_AP_SCRIPT`). */
    async function settingsAndSuite3220() {
      await keys("select", 1, 1500);
      await keep("details");
      await keys("select", 1, 3000);
      await keep("saved");
      await stillScreen(p, 3000, 120000);
      // the clock (the scenarios' set-clock-rh37)
      await keys("select", 1, 1500);
      await keys("down", 3);
      await keys("select", 1, 1000);
      await keys("down", 6);
      await keys("select", 1, 1000);
      await keys("select", 1, 1000);
      await keys("down");
      await keys("select", 1, 1000);
      for (const d of "1000") await tapPhone(p, d);
      await keys("select", 1, 1000);
      await keys("select", 1, 1500);
      await keys("down");
      await keys("select", 1, 1000);
      await keys("down");
      await keys("select", 1, 1000);
      for (const d of "23092026") await tapPhone(p, d);
      await keys("select", 1, 3000);
      await keys("end", 1, 3000);
      await stillScreen(p);
      await keep("clock");
      await dropSuite();
      await keys("select", 1, 1500);
      await keys("down", 7);
      await keys("select", 1, 1500);
      await keys("select", 1, 1500);
      await keys("select", 1, 3000);
      await keep("suites");
      await keys("select", 1, 3000);
    }

    /** The MIDlet dropped on the phone: installed over the cable by the browser's PC, then the idle screen again. */
    async function dropSuite() {
      const at = await centre(p, "[data-phone-keys]");
      await dragAndDrop(p, at, [jar]);
      await untilMachine(
        p,
        (s) => {
          const item = s?.content.items[0];
          if (item?.stage === "refused") throw new Error(`refused: ${item.words}`);
          return item?.stage === "installed" ? s : null;
        },
        "the MIDlet installed",
      );
      await stillScreen(p, 3000, 120000);
      await keep("installed");
      await keys("end", 1, 2000);
    }

    /** The suite's network access allowed each time it asks (the left key, which does nothing on its form), until the
     *  region hashes to an answer wanted: that hash. */
    async function allowedUntilAnswered() {
      let n = 0;
      return until(
        async () => {
          await stillScreen(p, 2000, 120000);
          const scale = (await state(p)).phone.scale;
          await click(p, '[role="menuitem"]', "Emulator");
          await click(p, '[role="menuitem"]', "Screenshot");
          const file = await dl.wait(".png");
          const png = readFileSync(file);
          rmSync(file);
          const h = regionHash(png, scale, region);
          if (wanted.includes(h)) return h;
          await keep(`asked-${++n}`);
          await keys("lsk", 1, 1000);
          await guestWait(p, await guestMs(p), 3000);
          return null;
        },
        300000,
        `the screen's ${region.join(",")} as answered (${answered})`,
      ).catch(async (e) => {
        await keep("not-answered");
        const s = await state(p);
        const net = s?.log.filter((l) => /relay|internet|NET /.test(l)).slice(-30);
        throw new Error(
          `${e.message}; the log's network lines: ${JSON.stringify(net)}; the page's errors: ${JSON.stringify(errors)}`,
          {
            cause: e,
          },
        );
      });
    }
  }

  async function test_first_run() {
    const good = opt("--good");
    if (!good) throw new Error("the first-run test needs --good ID (an image of the registry the server publishes)");
    // `--dsp lle`: the journey with DSP › LLE (the phone's own DSP code, translated in the browser by default)
    const lle = opt("--dsp") === "lle";
    const { b, p, errors } = await page(lle ? { at: withQuery(url, "dsp", "lle") } : {});
    try {
      // the log from the page's next load: everything it and its workers ask of anyone
      const log = await requestLog(b, p);
      await p.reload();
      await until(
        async () => {
          const s = await state(p);
          return s && s.phase === "ready" && !s.model.scanning ? s : null;
        },
        120000,
        "Home after the reload",
      );
      // Home: the gallery of the models this build runs, the model's among them
      const row = await until(
        async () => (await state(p))?.images.rows.find((r) => r.id === good) ?? null,
        60000,
        `${good} in the catalogue`,
      );
      const gallery = await until(
        () =>
          p.eval(
            `[...document.querySelectorAll('[aria-labelledby="ngfxe-models-h"] button[data-product]')].map((b) => b.dataset.product)`,
          ),
        30000,
        "Home's gallery",
      );
      // the model's page (from the gallery), its registry image's Start: the image fetched first, then its dialog
      await toModel(p, row.product);
      await toReadyMade(p, good);
      await askImage(p, good);
      const fetched = await transferEnd(p, good, "the download's end");
      await newPhoneDialog(p);
      // here: its own registry row, and no imported row of it
      const lists = await imageLists(p);
      // its dialog: the sound off (On restart), its closed section opened; then Start
      await setOption(p, "sound", false);
      // on the operator network: the restarted phone is watched until it registers
      const made = await create(p, "First-run phone", { network: true });
      const run = await powerOn(p, 20_000_000);
      // a Live change: the screen's size, at once (nothing waits for a restart)
      await inspector(p, "Configuration");
      await until(() => p.eval(`!!document.querySelector('select[name="scale"]')`), 10000, "the Configuration section");
      await choose(p, "scale", "2");
      const live = await until(
        async () => {
          const s = await state(p);
          return s?.phone.scale === 2 ? s : null;
        },
        10000,
        "the screen at 2 x",
      );
      const waitsAfterLive = await p.eval(`!!document.querySelector("[data-restart-bar]")`);
      // an On-restart change: the battery, taken by Restart now
      await choose(p, "battery", "cell");
      const bar = await until(
        () => p.eval(`document.querySelector("[data-restart-bar]")?.textContent ?? null`),
        10000,
        "the restart bar",
      );
      const before = (await state(p)).phone.battery_cell;
      // the Configuration section's own Restart now (where the menu is a sheet over the page, the stage's is behind it)
      await clickSettled(p, '[data-restart-bar="inline"] button', "Restart now");
      // its own confirmation, answered
      await until(
        () => p.eval(`!!document.querySelector('[role="alertdialog"]')`),
        10000,
        "Restart now's confirmation",
      );
      await clickSettled(p, '[role="alertdialog"] button', "Restart now");
      const restarted = await untilMachine(
        p,
        (s) => {
          return s?.phone.open && s.phone.state === "running" && s.phone.battery_cell === true ? s : null;
        },
        "the phone running again with the battery changed",
      ).catch(async (e) => {
        const s = await state(p);
        throw new Error(
          `${e.message}: ${JSON.stringify({ phone: s.phone, message: s.message, notice: s.notice, pending: s.pending, log: s.log.slice(-8) })}`,
        );
      });
      const barGone = !(await p.eval(`!!document.querySelector("[data-restart-bar]")`));
      // the restarted phone registered before the moment is kept: in a snapshot of its first ~0.5 s the firmware still
      // reads the power key as "stay on" and refuses a switch-off there; on a loaded host the press came that early and
      // the phone never switched off
      await untilMachine(p, (s) => (s?.phone.net === "registered" ? s : null), "the restarted phone registered");
      // a snapshot saved by its name
      await inspector(p, "Snapshots");
      await typeInto(p, "snapshot_name", "First-run moment");
      await clickSettled(p, 'form button[type="submit"]', "Save");
      const listed = await until(
        async () => {
          const s = await state(p);
          return (s?.snapshotsOf[made.key] ?? []).find((x) => x.name === "First-run moment") ?? null;
        },
        60000,
        "the snapshot listed by its name",
      );
      // stopped, then Home (whichever page it was started from); started again from there; the snapshot restored
      await stop(p);
      await until(async () => (await state(p))?.closing === false, 150000, "the stopped phone's files written");
      const home = await state(p);
      await powerOn(p, 1, "First-run phone");
      await inspector(p, "Snapshots");
      await until(
        () => p.eval(`!!document.querySelector('[aria-label="First-run moment"] button')`),
        30000,
        "the snapshot in the Snapshots section",
      );
      await restoreSnapshot(p, "First-run moment");
      const restored = await untilMachine(
        p,
        (s) => {
          return s?.notice?.text.includes("loaded") || s?.log.some((l) => l.includes("restored")) ? s : null;
        },
        "the snapshot restored",
      );
      // Stop's dialog on a desktop's window (each choice a row saying what is kept, the recommended one first and
      // focused, the one that keeps nothing last and apart); Switch off and stop (the phone's power key held, its
      // firmware shutting down), then stopped, and Home
      let answers = null;
      for (let i = 0; i < 3 && answers === null; i++) {
        await askStop(p);
        await until(() => p.eval(`!!document.querySelector("[data-stop-dialog]")`), 10000, "Stop's dialog");
        await sleep(500);
        const d = await stopDialog(p);
        // Switch off is offered once the phone's status says it is on (a moment after a restore); the dialog's rows are
        // fixed when it opens, so one opened too early is closed and asked again
        if (d.rows.some((r) => r.choice === "off")) answers = d;
        else {
          await answerStop(p, "Cancel");
          await until(
            async () => !(await p.eval(`!!document.querySelector("[data-stop-dialog]")`)),
            10000,
            "the dialog gone",
          );
          await sleep(1500);
        }
      }
      if (answers === null) throw new Error("Stop's dialog never offered Switch off and stop");
      const offAt = Date.now();
      await answerStop(p, "Switch off and stop");
      const off = await untilMachine(
        p,
        (s) => {
          return s && !s.phone.open && s.route === "home" ? s : null;
        },
        "switched off and stopped, and Home",
      );
      const offMs = Date.now() - offAt;
      // DSP › LLE: the phone ran its own DSP code with its translator, each session's translator report in the phone's
      // log (read from the browser's storage, nothing asked of the server)
      let emulated = null;
      if (lle) {
        emulated = {
          dsp: home.dsp,
          card: off.phones.find((ph) => ph.key === made.key)?.lle ?? null,
          ...xlatLines(await sessionLog(p, made.key)),
        };
      }
      // what the page and its workers asked for
      const { origin, pathname } = new URL(url);
      const app = pathname.endsWith("/") ? pathname : pathname.replace(/[^/]*$/, "");
      const kinds = log.map((r) => {
        if (r.url.startsWith("data:") || r.url.startsWith("blob:")) return "page";
        const u = new URL(r.url);
        // the page's relay asked whether it answers (the core's capability at its hello: the gateway env.json names, on
        // its own origin): a question with no body and nothing of the person's, listed apart, not as the registry index
        // (`catalogue`)
        if (r.method === "GET" && /\/api\/internet\/v\d+$/.test(u.pathname)) return "capability";
        if (r.method !== "GET" || u.origin !== origin) return "other";
        if (u.pathname.startsWith("/images/")) return u.pathname.endsWith(".json") ? "catalogue" : "image";
        return u.pathname.startsWith(app) ? "page" : "other";
      });
      const others = log.filter((_, i) => kinds[i] === "other");
      const checks = {
        from_the_gallery: Array.isArray(gallery) && gallery.includes(row.product),
        downloaded: fetched.end.kind === "done" && made.image === fetched.end.key,
        started: run.phone.state === "running",
        live_at_once: live.phone.scale === 2 && !waitsAfterLive,
        on_restart_after_restart_now:
          /Restart to apply 1 change(?!s)/.test(bar) && before === false && barGone && !!restarted,
        snapshot_saved: !!listed,
        // Home, with the model's page it was started from a click away
        stopped_back: home.route === "home" && home.flow.product === row.product && !home.phone.open,
        restored: !!restored,
        downloaded_listed_once: listedOnce(lists, good, fetched.end.key),
        stop_choices_say_what_is_kept: Object.values(stopJudged(answers)).every(Boolean),
        switched_off_and_stopped: !!off && !(off.message?.text ?? "").includes("before it switched off"),
        catalogue_asked: kinds.includes("catalogue"),
        image_downloaded: kinds.includes("image"),
        nothing_else: others.length === 0,
        ...(lle
          ? {
              emulated:
                emulated?.dsp === "lle" &&
                emulated.card === true &&
                // the journey's sessions: the first, its Restart now's, the one the snapshot was restored in
                emulated.runs.length >= 2,
            }
          : {}),
      };
      return {
        ok: Object.values(checks).every(Boolean) && errors.length === 0,
        checks,
        requests: {
          page: kinds.filter((k) => k === "page").length,
          catalogue: log.filter((_, i) => kinds[i] === "catalogue").map((r) => r.url),
          image: log.filter((_, i) => kinds[i] === "image").map((r) => r.url),
          capability: log.filter((_, i) => kinds[i] === "capability").map((r) => r.url),
          other: others,
        },
        phone: made,
        gallery,
        bar,
        snapshot: listed,
        stop: { answers, switch_off_ms: offMs, message: off?.message ?? null },
        emulated,
        errors,
      };
    } finally {
      await b.close();
    }
  }

  /** A page whose environment names a relay it cannot use says why, in the core's words, before any
   *  phone runs: the internet's reason must hold `--reason` (a part of it), and with `--links off` the host links' too. */
  async function test_internet_refused() {
    const want = opt("--reason", "");
    const { b, ready, errors } = await page();
    try {
      const why = (c) => ready.unavailable.find((u) => u.capability === c)?.reason ?? null;
      const internet = why("internet");
      const links = why("host_links");
      const linksOff = opt("--links", "on") === "off";
      const ok =
        !ready.capabilities.includes("internet") &&
        internet !== null &&
        internet.includes(want) &&
        (!linksOff || (links !== null && !ready.capabilities.includes("host_links"))) &&
        errors.length === 0;
      return { ok, internet, links, errors };
    } finally {
      await b.close();
    }
  }

  return { test_internet, test_relay_faults, test_counts, test_relay, test_first_run, test_internet_refused };
}
