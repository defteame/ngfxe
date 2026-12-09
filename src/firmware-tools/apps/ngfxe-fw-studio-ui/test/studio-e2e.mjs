// SPDX-License-Identifier: MPL-2.0
// The firmware studio's page in headless Chrome over the DevTools Protocol (tools/browser/cdp.mjs, ./studio-drive.mjs),
// with a fresh profile, the page served at --url (`…/studio/index.html`, e.g. by `npm run preview`). It drives the page
// as a person does (picker answered, rows and tabs clicked, exports downloaded) and reads the DOM
// and `window.__ngfxeStudio.state()`. Prints one JSON line; exits 0 when every step passed.
//
//   node test/studio-e2e.mjs --url URL --die FILE --installer FILE --phone FILE --picture FILE [--timeout-ms N]
//
// FILE: the die, the installer, a phone's flash image and a picture on it, as `ngfxe-fw-studio`'s `synth_fixture` example
// synthesises them (never a firmware byte).
// The steps: the page starts and the engine says ready; the die given to the picker opens to its regions (MCU, hole,
// PPM window, PMM category 0) and its open → tree time is reported; a region chosen in the tree; the Die view's checks
// and its strip; at a phone's width (390 px) the die's table puts its privacy under each row and nothing scrolls
// across (the page, the status bar, any box); the arrows walk the tree; the Hex view shows the PMM's own bytes; the die
// exported, byte for byte, with no question; a running export cancelled (the engine's worker restarted, its files
// reopened, the tree still answering); the phone's files (./studio-phone.mjs); the installer walked by its disclosures to
// `mcu.bin`, an MCU image. Each export is read by the browser's word (cdp.mjs's `chromeDownloads`): its own download's
// file once Chrome says it completed with the bytes it counted, never a file of its name already in the folder.
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { chromeDownloads, launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { studioDriver } from "./studio-drive.mjs";
import { phoneSteps } from "./studio-phone.mjs";

const args = process.argv.slice(2);
const opt = (n, d) => {
  const i = args.indexOf(n);
  return i >= 0 ? args[i + 1] : d;
};
const url = opt("--url", "");
const die = resolve(opt("--die", ""));
const installer = resolve(opt("--installer", ""));
const phone = resolve(opt("--phone", ""));
const picture = resolve(opt("--picture", ""));
const timeoutMs = Number(opt("--timeout-ms", "120000"));
const log = [];
const steps = [];

const sha = (b) => createHash("sha256").update(b).digest("hex");

async function main() {
  if (!url || ![die, installer, phone, picture].every((f) => existsSync(f))) {
    throw new Error("usage: studio-e2e.mjs --url URL --die FILE --installer FILE --phone FILE --picture FILE");
  }
  const downloads = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-studio-dl-"));
  const browser = await launch();
  const t0 = Date.now();
  try {
    const p = await openPage(browser.cdp, url, (l) => log.push(l));
    // a desktop window's size (1400 × 900)
    await p.send("Emulation.setDeviceMetricsOverride", {
      width: 1400,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });
    const told = await chromeDownloads(browser.cdp, downloads);
    const { state, when, row, button, text } = studioDriver(p, timeoutMs);
    const step = (name, extra = {}) => steps.push({ step: name, ok: true, ...extra });

    const ready = await when((s) => s.ready && s.engine, "the core and its engine ready");
    step("start", { ms: Date.now() - t0, host: (await state()).status?.backend ?? null, caps: ready.capabilities });

    // the die by the picker: its regions listed
    const t1 = Date.now();
    await p.setFiles("studio-file", [die]);
    const opened = await when(
      (s) =>
        ["MCU", "hole", "PPM window", "PMM category 0"].every((l) => s.rows.includes(l)) &&
        s.status?.last_open_ms != null,
      "the die's regions",
    );
    step("open", {
      rows: opened.rows,
      open_to_tree_ms_page: opened.status.last_open_ms,
      open_to_tree_ms_driver: Date.now() - t1,
    });

    // a region chosen; the Die view's checks; its strip
    await row("PPM window");
    await when((s) => s.selection?.region != null, "the region selected");
    await button("Die");
    await until(async () => (await text()).includes("unit-data"), timeoutMs, "the die checks");
    const body = await text();
    if (!/\bsize\s+pass/.test(body)) throw new Error("the size check does not pass");
    await p.eval(`document.querySelector('[aria-label^="MCU: 0x01000000"]').click()`);
    const mcu = await when((s) => s.selection?.region === 0, "the strip's MCU");
    step("die", { region: mcu.selection.region });

    // a phone's width (390 px): the die's table puts its privacy under each row, and nothing scrolls across, the page,
    // the status bar or any box in it
    const metrics = (width, height, mobile) =>
      p.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile });
    const regionsAttr = (name) =>
      p.eval(`document.querySelector('table[aria-label="Regions"]')?.getAttribute(${JSON.stringify(name)}) ?? null`);
    await metrics(390, 844, true);
    await until(async () => (await regionsAttr("data-privacy")) === "under", timeoutMs, "the die's table at 390 px");
    const across = await p.eval(`(() => {
      const over = [];
      const root = document.documentElement;
      if (root.scrollWidth > root.clientWidth) over.push({ box: "page", by: root.scrollWidth - root.clientWidth });
      for (const el of document.querySelectorAll("body *")) {
        const x = getComputedStyle(el).overflowX;
        const by = el.scrollWidth - el.clientWidth;
        if ((x === "auto" || x === "scroll") && by > 1) {
          const name = el.getAttribute("aria-label") ?? el.getAttribute("data-slot") ?? el.getAttribute("role") ?? "";
          over.push({ box: el.tagName.toLowerCase() + (name ? " " + name : ""), by });
        }
      }
      return over;
    })()`);
    if (across.length > 0) throw new Error(`wider than its box at 390 px: ${JSON.stringify(across)}`);
    step("narrow", { width: 390 });
    await metrics(1400, 900, false);
    await until(async () => (await regionsAttr("data-measure")) === "column", timeoutMs, "the die's table at 1400 px");

    // the arrows walk the tree
    await p.eval("document.body.focus()");
    await p.key({ code: "ArrowDown", key: "ArrowDown", windowsVirtualKeyCode: 40 }, true);
    await p.key({ code: "ArrowDown", key: "ArrowDown", windowsVirtualKeyCode: 40 }, false);
    await when((s) => s.selection?.region === 1, "ArrowDown to the hole");
    step("keys");

    // the Hex view: the PMM's pages as the die holds them (its last 16 KiB)
    const want = readFileSync(die);
    await row("PMM category 0");
    await button("Hex");
    await when((s) => /^d+$/.test(s.hex?.marks ?? ""), "the region's bytes");
    const drawn = await p.eval(`document.querySelector('[data-hex-row="0"]').textContent`);
    const at = want.length - 0x4000;
    const bytes = [...want.subarray(at, at + 16)].map((b) => b.toString(16).toUpperCase().padStart(2, "0"));
    const line = `${(0x1000000 + at).toString(16).toUpperCase().padStart(8, "0")}  ${bytes.slice(0, 8).join(" ")}  ${bytes.slice(8).join(" ")}  |`;
    if (!drawn.startsWith(line)) throw new Error(`the hex view's first row is ${drawn}, not ${line}`);
    step("hex", { drawn });

    // the die exported, under its name (its row's)
    const name = opened.rows[0];
    await row(name);
    await button("Export…");
    const file = await told.wait(name, timeoutMs);
    const got = readFileSync(file);
    if (sha(got) !== sha(want)) throw new Error(`the export's ${got.length} B are not the die's`);
    step("export", { bytes: got.length });

    // a running export cancelled: the engine's worker restarted (when it was running), the tree still answering
    rmSync(file);
    // the job's Cancel pressed the moment the page shows it (a person's click would come later than a fast export)
    await p.eval(`(() => {
      const press = () => {
        const b = [...document.querySelectorAll("[data-job] button")].find((e) => e.textContent.trim() === "Cancel");
        if (b) b.click();
        return Boolean(b);
      };
      const o = new MutationObserver(() => {
        if (press()) o.disconnect();
      });
      o.observe(document.body, { subtree: true, childList: true });
    })()`);
    await button("Export…");
    // no job to cancel when the press opened a dialog instead: the timeout names it
    const cancelled = await when((s) => s.jobs.some((j) => j.state.kind === "cancelled"), "the job cancelled").catch(
      async (e) => {
        const open = await p.eval(`[...document.querySelectorAll('[role="alertdialog"], [role="dialog"]')]
          .map((d) => document.getElementById(d.getAttribute("aria-labelledby") ?? "")?.textContent ?? "untitled")
          .join("; ")`);
        throw new Error(open ? `${e.message}; a dialog open: ${open}` : e.message);
      },
    );
    const restarted = cancelled.log.some((l) => l.includes("Restarted; files reopened"));
    await row("MCU");
    await when((s) => s.selection?.region === 0, "the tree answering after the cancel");
    step("cancel", { restarted });

    const files = await phoneSteps(p, studioDriver(p, timeoutMs), {
      phone,
      picture,
      die: name,
      timeoutMs,
      open: (f) => p.setFiles("studio-file", [f]),
      saved: async (suffix, press) => {
        await press();
        return readFileSync(await told.wait(suffix, timeoutMs));
      },
    });
    step("phone", files);

    // the installer, walked by its disclosures to mcu.bin
    await p.setFiles("studio-file", [installer]);
    const path = ["synthetic.exe", "@overlay", "Disk1", "@is", "mcu.bin"];
    for (let k = 0; k + 1 < path.length; k++) {
      const [n, child] = [path[k], path[k + 1]];
      let rows = [];
      await until(
        async () => {
          rows = (await state()).rows;
          if (rows.includes(child)) return true;
          await p.eval(`(() => {
            const b = document.querySelector('[aria-label="Expand ${n}"]');
            if (b) b.click();
          })()`);
          return false;
        },
        timeoutMs,
        `${n} expanded to ${child}`,
      ).catch((e) => {
        throw new Error(`${e.message}; the rows: ${rows.join(", ")}`);
      });
    }
    await row("mcu.bin");
    const sel = await when((s) => s.selection?.path.endsWith("mcu.bin"), "mcu.bin selected");
    await button("Die");
    await until(async () => (await text()).includes("a DCT-4 MCU image"), timeoutMs, "an MCU image's map");
    step("installer", { path: sel.selection.path.split("!").slice(1).join("!") });
    const errors = log.filter((l) => l.startsWith("exception"));
    if (errors.length > 0) throw new Error(`exceptions on the page: ${errors.join("; ")}`);
    return { ok: true, browser: browser.product, steps, log: log.slice(-20) };
  } finally {
    await browser.close();
    rmSync(downloads, { recursive: true, force: true });
  }
}

main()
  .then((r) => {
    console.log(JSON.stringify(r));
    process.exit(0);
  })
  .catch((e) => {
    console.log(JSON.stringify({ ok: false, error: String(e?.message ?? e), steps, log: log.slice(-40) }));
    process.exit(1);
  })
  .finally(() => sleep(0));
