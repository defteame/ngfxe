// SPDX-License-Identifier: MPL-2.0
// The web app cross-origin isolated, in headless Chrome (tools/browser/cdp.mjs) or Playwright's WebKit (Safari's
// engine), against a server that serves it (the local stack, deploy/local; a hosted site; `npm run preview`): each
// check a JSON line, exit 0 when all passed.
//
//   node test/isolation.mjs --url URL --good ID [--engine chrome|webkit] [--hle-steps N] [--lle-steps N]
//
// - `isolated`: the page's `crossOriginIsolated`, and About's words for it;
// - `headers`: every resource the page loaded (`performance` entries), asked again from Node for its COEP, CORP and
//   COOP; a same-origin resource with none, or another origin's that is neither CORS nor `cross-origin` CORP, is
//   listed;
// - `home`: Home's models, each one's picture loaded;
// - `image`: the registry's flash image `--good` downloaded from a model's page;
// - `hle`: a phone made of it and started on HLE past `--hle-steps` (20 M), its display lit; About this phone's
//   `isolation` line; stopped;
// - `lle`: the page again with `?dsp=lle`, a second phone of the image started at full speed on its own DSP code past
//   `--lle-steps` (150 M), on the network; the core's worker isolated, its maker alive and its answers through the ring
//   (none as messages); stopped;
// - `relay`: the relay's question (`GET` on the relay `env.json` names, cross-origin with cookies) answered on the
//   isolated page, and the core's internet capability; skipped where the page names no relay.
//
// WebKit needs `NGFXE_PLAYWRIGHT` (a folder with node_modules/playwright), as tools/measure/ngfxe-bench/js/app.mjs has
// it. The drive helpers (./drive.mjs) run there over a page that answers as cdp.mjs's does.
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import {
  click,
  clickImage,
  clickSettled,
  create,
  newPhoneDialog,
  forgetPhone,
  powerOn,
  reveal,
  state,
  stateWhen,
  stop,
  toReadyMade,
  getImage,
} from "./drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const url = opt("--url");
const good = opt("--good");
const engine = opt("--engine", "chrome");
const hleSteps = Number(opt("--hle-steps", "20000000"));
const lleSteps = Number(opt("--lle-steps", "150000000"));
if (!url || !good || !["chrome", "webkit"].includes(engine)) {
  console.error(
    "usage: node test/isolation.mjs --url URL --good ID [--engine chrome|webkit] [--hle-steps N] [--lle-steps N]",
  );
  process.exit(2);
}

/** The core's worker's maker, read in the worker's own scope (`@ngfxe/core`'s hook, `ngfxeXlatMaker`). */
const MAKER_STATE = `(() => {
  const h = self.ngfxeXlatMaker;
  return {
    isolated: self.crossOriginIsolated === true,
    maker: !!h,
    alive: h ? h.alive : null,
    ring: h ? h.ring : null,
    answers: h && h.answers ? { ...h.answers } : null,
  };
})()`;

/** What a scope fetched (its `performance` timeline's resources: each URL and what fetched it) and its own script. */
const FETCHED = `[{ name: location.href, by: "document" }, ...performance.getEntriesByType("resource").map((e) => ({ name: e.name, by: e.initiatorType }))]`;

/** A browser and the page in it, answering as cdp.mjs's page does (`eval`, `click`, `key`, `send`'s two uses here,
 *  `state`, `goto`), plus `maker()` (the LLE worker's maker, or null), `fetched()` (what the page and its workers
 *  fetched) and `close`. */
async function browser(at) {
  if (engine === "webkit") {
    const home = process.env.NGFXE_PLAYWRIGHT;
    if (!home) throw new Error("--engine webkit needs NGFXE_PLAYWRIGHT (a folder with node_modules/playwright)");
    const pw = await import(pathToFileURL(join(home, "node_modules", "playwright", "index.mjs")).href);
    const wb = await pw.webkit.launch({ headless: true });
    const ctx = await wb.newContext({ viewport: { width: 1440, height: 900 } });
    const page = await ctx.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(`exception: ${e.message}`));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(`console.error: ${m.text()}`);
    });
    await page.goto(at);
    const p = {
      eval: (e) => page.evaluate(e),
      click: (x, y) => page.mouse.click(x, y),
      key: (k, down) => (down ? page.keyboard.down(k.key) : page.keyboard.up(k.key)),
      async send(method, params) {
        if (method === "Input.insertText") return page.keyboard.insertText(params.text);
        if (method === "Page.captureScreenshot") {
          return { data: (await page.screenshot({ clip: params.clip })).toString("base64") };
        }
        throw new Error(`${method}: not in WebKit's adapter`);
      },
      state: () => page.evaluate("window.__ngfxe ? window.__ngfxe.state() : null").catch(() => null),
      goto: (u) => page.goto(u),
      shot: (file) => page.screenshot({ path: file }),
      fetched: async () => {
        const all = await page.evaluate(FETCHED);
        for (const w of page.workers()) all.push(...((await w.evaluate(FETCHED).catch(() => [])) ?? []));
        return all;
      },
      maker: async () => {
        for (const w of page.workers().reverse()) {
          if (!/worker-lle/.test(w.url())) continue;
          const v = await w.evaluate(MAKER_STATE).catch(() => null);
          if (v) return v;
        }
        return null;
      },
    };
    return { p, errors, product: `WebKit ${wb.version()} (Playwright)`, close: () => wb.close() };
  }
  const b = await launch({ args: ["--mute-audio"] });
  const errors = [];
  const p = await openPage(b.cdp, at, (l) => {
    if (l.startsWith("exception") || l.startsWith("console.error")) errors.push(l);
  });
  p.goto = (u) => p.send("Page.navigate", { url: u });
  // the LLE worker that answers (the last attached first: a worker the page replaced may still be listed)
  p.maker = async () => {
    for (const w of p.workers().reverse()) {
      if (w.type !== "worker" || !/worker-lle/.test(w.url)) continue;
      const v = await p.evalIn(w.session, MAKER_STATE).catch(() => null);
      if (v) return v;
    }
    return null;
  };
  p.fetched = async () => {
    const all = await p.eval(FETCHED);
    for (const w of p.workers()) all.push(...((await p.evalIn(w.session, FETCHED).catch(() => [])) ?? []));
    return all;
  };
  return { p, errors, product: b.product, close: () => b.close() };
}

/** The app's Home once it has started. */
async function started(p) {
  const s = await until(
    async () => {
      const s = await state(p);
      return s && s.phase !== "starting" && !s.model.scanning ? s : null;
    },
    120000,
    "the app's Home",
  );
  if (s.phase !== "ready") throw new Error(`the app did not start: ${s.startError}`);
  return s;
}

/** About this phone's `isolation` line (Help › About this phone…: its Isolation fact), the dialog closed after. */
async function aboutLine(p) {
  await until(
    () => p.eval(`[...document.querySelectorAll('[role="menuitem"]')].some((e) => e.textContent.includes("Help"))`),
    30000,
    "the running phone's menus",
  ).catch(async (e) => {
    const items = await p.eval(
      `({ menus: [...document.querySelectorAll('[role="menuitem"], [role="menubar"]')].map((e) => e.textContent.slice(0, 40)), buttons: [...document.querySelectorAll("button")].map((b) => (b.getAttribute("aria-label") ?? b.textContent).slice(0, 30)), w: innerWidth, h: innerHeight, route: window.__ngfxe?.state()?.route })`,
    );
    if (p.shot) await p.shot(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), `isolation-${engine}-menus.png`));
    throw new Error(`${e.message}: ${JSON.stringify(items)} at ${await p.eval("location.href")}`);
  });
  await click(p, '[role="menuitem"]', "Help");
  await clickSettled(p, '[role="menuitem"]', "About this phone");
  const value = await until(
    () =>
      p.eval(`(() => {
        const dt = [...document.querySelectorAll('[role="dialog"] [data-about-facts] dt')]
          .find((e) => e.textContent.trim() === "Isolation");
        return dt?.nextElementSibling?.textContent.trim() ?? null;
      })()`),
    10000,
    "About this phone",
  );
  await clickSettled(p, '[role="dialog"] [data-slot="dialog-close"]', "Close");
  await until(async () => !(await p.eval(`!!document.querySelector('[role="dialog"]')`)), 5000, "About closed");
  return `isolation ${value}`;
}

/** Each resource in `fetched`, asked again from Node for its isolation headers (another origin's with the page's
 *  `Origin`, for its CORS answer). */
async function headersOf(fetched) {
  const page = new URL(url);
  const seen = new Map();
  for (const { name, by } of fetched.filter((f) => /^https?:/.test(f.name))) {
    const u = new URL(name);
    const same = u.origin === page.origin;
    if (same) u.search = u.pathname.startsWith("/images/") || u.pathname.startsWith("/api/") ? u.search : "";
    if (seen.has(u.href)) continue;
    const method = u.pathname === "/api/internet" || !same ? "GET" : "HEAD";
    // not followed: a redirect (the image service's 302 to its store's presigned URL) is judged as the server sent it
    const r = await fetch(u.href, { method, redirect: "manual", headers: same ? {} : { origin: page.origin } }).catch(
      (e) => e,
    );
    const h = (k) => (r instanceof Error ? null : r.headers.get(k));
    if (!(r instanceof Error)) await r.body?.cancel();
    seen.set(u.href, {
      path: same ? u.pathname : `${u.origin}${u.pathname}`,
      by,
      sameOrigin: same,
      status: r instanceof Error ? String(r) : r.status,
      ...(h("location") ? { location: new URL(h("location")).origin } : {}),
      coop: h("cross-origin-opener-policy"),
      coep: h("cross-origin-embedder-policy"),
      corp: h("cross-origin-resource-policy"),
      acao: h("access-control-allow-origin"),
    });
  }
  return [...seen.values()];
}

/** Whether a resource is fine on an isolated page: its own origin's with the three headers; another origin's fetched
 *  with CORS (the app's `fetch`es are CORS requests), or loaded without CORS (an image, script or style) with
 *  `Cross-Origin-Resource-Policy: cross-origin`. */
function fine(r) {
  if (r.sameOrigin) return r.coep === "require-corp" && r.corp === "same-origin" && r.coop === "same-origin";
  return r.by === "fetch" || r.by === "xmlhttprequest" ? r.acao !== null : r.corp === "cross-origin";
}

const results = [];
const say = (r) => {
  results.push(r);
  console.log(JSON.stringify(r));
};

forgetPhone();
const { p, errors, product, close } = await browser(url);
let code = 0;
try {
  const home = await started(p);
  say({ test: "browser", ok: true, product, url });

  // isolated
  const iso = await p.eval(`({ isolated: globalThis.crossOriginIsolated === true, secure: isSecureContext })`);
  say({ test: "isolated", ok: iso.isolated, ...iso });

  // Home: the gallery and each model's picture (its skin package's photo, the app's own skins/<id>/)
  const gallery = await until(
    () =>
      p.eval(`(() => {
        const bs = [...document.querySelectorAll('[aria-labelledby="ngfxe-models-h"] button[data-product]')];
        if (bs.length === 0) return null;
        const imgs = bs.map((b) => b.querySelector("img")).filter((i) => i);
        if (imgs.length < bs.length || imgs.some((i) => !i.complete)) return null;
        return { models: bs.map((b) => b.dataset.product), pictures: imgs.length,
          loaded: imgs.filter((i) => i.naturalWidth > 0).length, src: imgs[0]?.currentSrc ?? null };
      })()`),
    60000,
    "Home's gallery with its pictures",
  );
  say({
    test: "home",
    ok: gallery.models.length > 0 && gallery.pictures > 0 && gallery.loaded === gallery.pictures,
    ...gallery,
    phase: home.phase,
  });

  // the registry's image
  await toReadyMade(p, good);
  const download = await getImage(p, good, "the download's end");
  say({ test: "image", ok: download.end.kind === "done", id: good, end: download.end });

  // a phone shows on an OffscreenCanvas the core's worker draws: a browser without one (Playwright's WebKit on Windows)
  // runs no phone in the page, isolated or not; there the probe runs the phones (tools/measure/ngfxe-bench/js/app.mjs)
  const canvas = await p.eval(
    `typeof OffscreenCanvas === "function" && typeof HTMLCanvasElement.prototype.transferControlToOffscreen === "function"`,
  );
  const fetched = [];
  if (canvas) {
    // a phone of it, the stand-in DSP (the machine module)
    await until(
      () => p.eval(`!!document.querySelector('[data-image=${JSON.stringify(good)}] button[data-start-new]')`),
      30000,
      "the row's Start",
    );
    await clickImage(p, good, "Start");
    const made = await create(p, `Isolated ${engine}`);
    const hle = await powerOn(p, hleSteps);
    const on = await stateWhen(
      p,
      (s) => s.phone.open && s.phone.powered === true,
      60000,
      "the phone switched on",
    ).catch(() => null);
    const aboutHle = await aboutLine(p);
    say({
      test: "hle",
      // "isolated" alone: the DSP's work through shared memory (the ring off says so after it)
      ok: hle.phone.state === "running" && on !== null && aboutHle !== null && /^isolation\s+isolated$/.test(aboutHle),
      phone: made.name,
      steps: hle.phone.steps,
      powered: on !== null,
      about: aboutHle,
    });
    // what the HLE page and its workers fetched (the machine module, the catalogue, the image's member and stamp)
    fetched.push(...(await p.fetched()));
    await stop(p);
  } else {
    fetched.push(...(await p.fetched()));
    say({ test: "hle", ok: true, skipped: "this browser has no OffscreenCanvas: no phone in the page (the probe's)" });
  }

  // the relay's question, as the core asks it at its start (the relay the page's env.json names; none: skipped)
  const relay = await p.eval(
    `fetch("env.json", { cache: "no-cache" })
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null)
      .then((env) => {
        const at = env && env.internet && env.internet.relay;
        if (!at) return null;
        return fetch(at, { mode: "cors", credentials: "include" }).then(
          async (r) => ({ relay: at, status: r.status, body: await r.text() }),
          (e) => ({ relay: at, status: 0, body: String(e) }),
        );
      })`,
  );
  const unavailable = (await state(p)).unavailable;
  say(
    relay === null
      ? { test: "relay", ok: true, skipped: "the page's environment names no relay" }
      : {
          test: "relay",
          ok:
            relay.status === 200 &&
            /"proxy":\s*true/.test(relay.body) &&
            !unavailable.some((u) => u.capability === "internet"),
          ...relay,
          unavailable,
        },
  );

  // the same phone with its own DSP code: the LLE module, its translator's maker on a second worker
  const lleUrl = new URL(url);
  lleUrl.searchParams.set("dsp", "lle");
  await p.goto(lleUrl.href);
  await sleep(1000);
  await started(p);
  await stateWhen(p, (s) => s.dsp === "lle", 30000, "the page's DSP the phone's own code");
  if (!canvas) {
    // the LLE worker and its maker as the page started them (no phone: the probe's runs take the answers)
    const idle = await until(async () => (await p.maker()) ?? null, 30000, "the LLE worker's maker").catch(() => null);
    fetched.push(...(await p.fetched()));
    say({
      test: "lle",
      ok: idle !== null && idle.isolated && idle.alive === true && idle.ring === true,
      skipped: "the phone: this browser has no OffscreenCanvas (the probe's runs: ngfxe-bench's js/app.mjs)",
      maker: idle,
    });
  } else {
    // a phone's DSP is its own: a second phone of the image, DSP › LLE
    await toReadyMade(p, good);
    await until(
      () => p.eval(`!!document.querySelector('[data-image=${JSON.stringify(good)}] button[data-start-new]')`),
      30000,
      "the row's Start on the LLE page",
    );
    await clickImage(p, good, "Start");
    await newPhoneDialog(p);
    // the DSP: the Phone section's (its sections closed at first)
    await reveal(p, '[role="radio"][value="lle"]');
    const emulated = `!!document.querySelector('[role="radio"][value="lle"][data-state="checked"]')`;
    if (!(await p.eval(emulated))) await click(p, "label", "LLE (exact DSP code, slower)");
    await until(() => p.eval(emulated), 10000, "DSP › LLE chosen");
    // on the operator network: the LLE phone is watched until it registers
    const madeLle = await create(p, `Isolated ${engine} LLE`, { network: true, dsp: "lle" });
    const lle = await powerOn(p, 1, madeLle.name);
    await click(p, '[role="menuitem"]', "Emulator");
    await clickSettled(p, '[role="menuitemradio"]', "Unlimited");
    const ran = await stateWhen(
      p,
      (s) => s.phone.open && s.phone.steps >= lleSteps && s.phone.net === "registered",
      900000,
      `the LLE phone past ${lleSteps} steps, on the network`,
    ).catch(async (e) => ({ ...(await state(p)), failed: String(e) }));
    const maker = await until(async () => (await p.maker()) ?? null, 30000, "the LLE worker's maker").catch(() => null);
    fetched.push(...(await p.fetched()));
    const aboutLle = await aboutLine(p);
    say({
      test: "lle",
      ok:
        !ran.failed &&
        maker !== null &&
        maker.isolated &&
        maker.alive === true &&
        maker.ring === true &&
        (maker.answers?.ring ?? 0) > 0 &&
        maker.answers?.messages === 0,
      steps: ran.phone?.steps ?? null,
      net: ran.phone?.net ?? null,
      title: ran.title ?? null,
      started: lle.phone.state,
      maker,
      ...(maker === null ? { workers: p.workers?.() ?? null } : {}),
      about: aboutLle,
      ...(ran.failed ? { failed: ran.failed } : {}),
    });
    await stop(p);
  }

  // every resource the two pages and their workers fetched
  const res = await headersOf(fetched);
  const bad = res.filter((r) => !fine(r));
  say({
    test: "headers",
    ok: bad.length === 0,
    resources: res.length,
    bad,
    list: res.map((r) => `${r.path} (${r.by}${r.sameOrigin ? "" : `, ACAO ${r.acao}`})`),
  });
  say({ test: "errors", ok: errors.length === 0, errors: errors.slice(0, 20) });
} catch (e) {
  say({ test: "failed", ok: false, error: String(e?.stack ?? e), errors: errors.slice(0, 20) });
} finally {
  await close();
}
if (results.some((r) => !r.ok)) code = 1;
process.exit(code);
