// SPDX-License-Identifier: MPL-2.0
// The firmware studio's screenshots for review: its states at a run of windows, in the dark and the light mode, under
// a mouse (or a finger), each `<state>__<width>__<pointer>__<mode>.png`, as the shot matrix names its own, so
// `tools/browser/shot-diff.mjs` compares a run with its baseline. Headless Chrome over the DevTools Protocol
// (`tools/browser/cdp.mjs`, `tools/browser/shoot.mjs`), a fresh profile each window, driven as `./studio-drive.mjs`
// drives it.
//
//   node test/studio-shots.mjs --dir DIST|--url URL --out DIR [--die FILE] [--widths W,…] [--modes dark,light]
//        [--pointers mouse,finger]
//
// - `--dir`: a web build's folder (the studio in its `studio/`), served here with its headers; `--url`: the studio's
//   page already served (`…/studio/index.html`).
// - `--die`: a die `ngfxe-fw-studio`'s `synth_fixture` example synthesises (never a firmware byte): with it, the states
//   of an open file too.
// - `--widths`: 1400 (the program's window), 1024 and 600 (the explorer over the views) by default; `--pointers`: a
//   mouse by default (a finger's run: 600 and 390).
//
// The states: `empty` (no file); the menu bar's `menu-file`, `menu-view`, `menu-help`; `settings`; `palette`; `about`;
// and with a die: `tree`, `details` (a region chosen), `die`, `hex` (masked), `reveal-ask`, `revealed`, `export-ask`,
// `bottom` (the jobs, log and diagnostics), `bottom-log` and `bottom-diagnostics` (its other tabs), `toast` (a path
// copied). And the studio's own controls in their states, each a strip (the shot matrix's `stripFor`: at rest, under
// the pointer, with the keyboard's focus, focused by a press where it is a field, and held), its findings in the JSON
// beside it: `strip-settings`, `strip-commands` (the palette's hint), `strip-open` (the explorer's Open…), and with a
// die `strip-tree-row`, `strip-tab` (a view's tab not chosen), `strip-export` and `strip-go-to` (the hex view's
// field). A state the page cannot reach is said and left out; exit 1 where any was.

import { mkdirSync } from "node:fs";
import { resolve } from "node:path";

import { launch, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { seedOf, serveDir, shotPage, windowArgs, windowsOf } from "../../../../../tools/browser/shoot.mjs";
import { stripFor } from "../../../../../tools/browser/strips.mjs";
import { studioDriver } from "./studio-drive.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const list = (name, dflt) => (opt(name) ?? dflt).split(",").filter((s) => s !== "");
const out = opt("--out");
const dir = opt("--dir");
const die = opt("--die") ? resolve(opt("--die")) : null;
if (!out || (!dir && !opt("--url"))) {
  console.error("usage: node test/studio-shots.mjs --dir DIST|--url URL --out DIR [--die FILE] [--widths W,…] …");
  process.exit(2);
}
mkdirSync(out, { recursive: true });
const windows = windowsOf(
  list("--widths", "1400,1024,600"),
  list("--pointers", "mouse"),
  list("--modes", "dark,light"),
);

/** What a shot hides, as the shot matrix masks what is live: the open's time in the status bar (a figure of the
 *  machine's pace, other every run). */
const STEADY = `(() => {
  for (const el of document.querySelectorAll("body *"))
    if (el.children.length === 0 && /^Opened in [\\d,.]+ ms$/.test(el.textContent.trim())) el.style.visibility = "hidden";
  return true;
})()`;

/** How long the page is given to reach a state, ms. */
const TIMEOUT_MS = 60_000;

const served = dir ? await serveDir(dir) : null;
const url = served ? new URL("studio/index.html", served.url).href : opt("--url");
const missed = [];
try {
  for (const ctx of windows) {
    const b = await launch({ args: windowArgs(ctx) });
    try {
      // Copy path writes to the clipboard: allowed, so its toast says it was copied
      await b.cdp
        .send("Browser.grantPermissions", { permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"] })
        .catch(() => {});
      const p = await shotPage(b, ctx, { seed: seedOf(ctx.mode) });
      await p.go(url);
      const s = studioDriver(p, TIMEOUT_MS);
      await s.when((st) => st.ready && st.engine, "the studio and its engine ready");
      /** A state: its steps, its shot, then what closes it; one that fails is said and left out. */
      const state = async (name, steps, after = async () => {}) => {
        try {
          await steps();
          await p.eval(STEADY);
          await p.keep(out, name);
        } catch (e) {
          missed.push(`${name}__${ctx.size}__${ctx.pointer}__${ctx.mode}: ${String(e.message ?? e).split("\n")[0]}`);
        } finally {
          await after().catch(() => {});
        }
      };
      /** A control's strip: the first shown `sel` whose label or words hold `text`. */
      const strip = async (name, sel, text = "") => {
        try {
          const st = await stripFor(p, ctx, sel, text);
          if (st === null) throw new Error(`no ${sel} ${text} in sight`.trim());
          p.keepPicture(out, name, st.png, { control: st.label, cells: st.cells, checks: st.checks });
        } catch (e) {
          missed.push(`${name}__${ctx.size}__${ctx.pointer}__${ctx.mode}: ${String(e.message ?? e).split("\n")[0]}`);
        }
      };
      await state("empty", () => sleep(300));
      await strip("strip-settings", 'button[aria-label="Settings"]');
      await strip("strip-commands", "[data-palette-hint]");
      await strip("strip-open", 'aside[aria-label="Explorer"] button', "Open…");
      for (const menu of ["File", "View", "Help"])
        await state(
          `menu-${menu.toLowerCase()}`,
          () => s.menu(menu),
          () => p.escape(),
        );
      await state(
        "settings",
        () => p.press('button[aria-label="Settings"]'),
        () => p.escape(),
      );
      await state(
        "palette",
        async () => {
          await p.key("k", "KeyK", 75, 2);
          // the top bar's Commands field, where the keys did not reach the page
          if (!(await p.has("[cmdk-root]"))) await p.press("button", "Commands");
          await until(() => p.has("[cmdk-root]"), 5000, "the palette");
        },
        () => p.escape(),
      );
      await state(
        "about",
        async () => {
          await s.menu("Help", "About");
          await sleep(300);
        },
        () => p.escape(),
      );
      if (die !== null) {
        await state("tree", async () => {
          await p.setFiles("studio-file", [die]);
          await s.when((st) => st.rows.includes("PPM window"), "the die's regions");
        });
        await strip("strip-tree-row", '[role="treeitem"]', "PPM window");
        await state("details", async () => {
          await s.row("PPM window");
          await s.when((st) => st.selection?.region != null, "the region chosen");
          await s.button("Details");
        });
        await state("die", () => s.button("Die"));
        await state("hex", async () => {
          await s.row("PMM category 0");
          await s.button("Hex");
          await s.when((st) => st.hex?.marks.includes("m"), "the masked bytes");
        });
        await strip("strip-go-to", 'input[aria-label="Go to"]');
        await strip("strip-export", "button", "Export…");
        await state(
          "reveal-ask",
          () => s.button("Reveal unit data…"),
          () => p.escape(),
        );
        await state("revealed", async () => {
          await s.button("Reveal unit data…");
          await s.button("Reveal");
          await s.when((st) => st.hex && !st.hex.marks.includes("m"), "the revealed bytes");
        });
        await state(
          "export-ask",
          () => s.button("Export…"),
          () => p.escape(),
        );
        await state(
          "bottom",
          async () => {
            await s.button("Mask unit data");
            // the bottom panel shown (a check item of the View menu), where it is not yet
            if (!(await p.has('[aria-label="Jobs, log and diagnostics"]'))) {
              await s.menu("View");
              await p.press('[role="menuitemcheckbox"]', "Jobs, log and diagnostics");
            }
            await sleep(300);
          },
          () => p.escape(),
        );
        for (const tab of ["Log", "Diagnostics"])
          await state(`bottom-${tab.toLowerCase()}`, async () => {
            await p.press('[aria-label="Jobs, log and diagnostics"] [role="tab"]', tab);
            await until(
              () =>
                p.eval(
                  `[...document.querySelectorAll('[aria-label="Jobs, log and diagnostics"] [role="tab"]')].some((t) => t.textContent.startsWith(${JSON.stringify(tab)}) && t.getAttribute("aria-selected") === "true")`,
                ),
              5000,
              `the ${tab} tab`,
            );
          });
        await state("toast", async () => {
          await s.button("Copy path");
          await until(() => p.has("[data-sonner-toast]"), 5000, "the toast");
        });
        // last: a tab focused is a tab chosen (the kit's tabs follow the focus), so its strip would leave the views
        // after it on Details, not the hex they show
        await strip("strip-tab", '[role="tab"]', "Details");
      }
    } catch (e) {
      missed.push(`${ctx.size}__${ctx.pointer}__${ctx.mode}: ${String(e.message ?? e).split("\n")[0]}`);
    } finally {
      await b.close();
    }
  }
} finally {
  await served?.close();
}
for (const m of missed) console.log(`studio-shots: not reached: ${m}`);
console.log(`studio-shots: ${windows.length} windows, ${missed.length} states not reached; ${out}`);
process.exit(missed.length > 0 ? 1 : 0);
