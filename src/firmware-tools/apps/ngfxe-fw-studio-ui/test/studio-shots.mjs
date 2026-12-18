// SPDX-License-Identifier: MPL-2.0
// The firmware studio's screenshots for review: its states at a run of windows, in the dark and the light mode, under
// a mouse (or a finger), each `<state>__<width>__<pointer>__<mode>.png`, as the shot matrix names its own, so
// `tools/browser/shot-diff.mjs` compares a run with its baseline. Headless Chrome over the DevTools Protocol
// (`tools/browser/cdp.mjs`, `tools/browser/shoot.mjs`), a fresh profile each window, driven as `./studio-drive.mjs`
// drives it.
//
//   node test/studio-shots.mjs --dir DIST|--url URL --out DIR [--die FILE] [--phone FILE] [--widths W,…]
//        [--modes dark,light] [--pointers mouse,finger]
//
// - `--dir`: a web build's folder (the studio in its `studio/`), served here with its headers; `--url`: the studio's
//   page already served (`…/studio/index.html`).
// - `--die`: a die `ngfxe-fw-studio`'s `synth_fixture` example synthesises (never a firmware byte): with it, the states
//   of an open file too.
// - `--phone`: the phone's flash image the same example writes beside the die (`phone.nor`, made files alone): with it,
//   the states of its contents.
// - `--widths`: 1400 (the program's window), 1024 and 600 (the explorer over the views) by default; `--pointers`: a
//   mouse by default (a finger's run: 600 and 390).
//
// The states: `empty` (no file); the menu bar's `menu-file`, `menu-view`, `menu-help`; `settings`; `palette`; `about`;
// and with a die: `tree`, `details` (a region chosen), `die`, `hex`, `bottom` (the jobs, log and diagnostics),
// `bottom-log` and `bottom-diagnostics` (its other tabs), `toast` (a path copied). With a phone: `phone-files`,
// `phone-tree` (the files in the explorer), `phone-file` (one chosen), `phone-preview`, `phone-save-all`, `phone-deleted`
// (a deleted file chosen), `phone-records`, `phone-record` (one chosen), `phone-hex` (a record's bytes and what they are)
// and `phone-die` (its pages); with a die too, `compare` (the phone held against it). And the studio's own controls in
// their states, each a strip (the shot matrix's `stripFor`: at rest, under the pointer, with the keyboard's focus, focused
// by a press where it is a field, and held), its findings in the JSON beside it: `strip-settings`, `strip-commands` (the
// palette's hint), `strip-open` (the explorer's Open…), and with a die `strip-tree-row`, `strip-tab` (a view's tab not
// chosen), `strip-export` and `strip-go-to` (the hex view's field). A state the page cannot reach is said and left out;
// exit 1 where any was.

import { mkdirSync } from "node:fs";
import { basename, resolve } from "node:path";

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
const phone = opt("--phone") ? resolve(opt("--phone")) : null;
if (!out || (!dir && !opt("--url"))) {
  console.error("usage: node test/studio-shots.mjs --dir DIST|--url URL --out DIR [--die FILE] [--phone FILE] …");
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
          await s.when((st) => /^d+$/.test(st.hex?.marks ?? ""), "the bytes");
        });
        await strip("strip-go-to", 'input[aria-label="Go to"]');
        await strip("strip-export", "button", "Export…");
        await state(
          "bottom",
          async () => {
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
      if (phone !== null) {
        const listed = (name) => `[role="grid"][aria-label=${JSON.stringify(name)}] [role="row"]`;
        await state("phone-files", async () => {
          await p.setFiles("studio-file", [phone]);
          await s.when((st) => st.rows.includes("phone.nor"), "the phone's image");
          await s.row("phone.nor");
          await s.button("Contents");
          await until(() => p.has(listed("Files")), TIMEOUT_MS, "the files");
        });
        await state("phone-tree", async () => {
          // the phone's rows are after the die's
          for (const row of ["Files", "Gallery"]) {
            const last = `[...document.querySelectorAll('[aria-label="Expand ${row}"]')].at(-1)`;
            await until(() => p.eval(`(() => { const b = ${last}; b?.click(); return !!b; })()`), 5000, `${row}'s row`);
            await until(() => p.has(`[aria-label="Collapse ${row}"]`), 5000, `${row} open`);
          }
          await sleep(300);
        });
        await state("phone-file", async () => {
          await p.press(listed("Files"), "Sunset.png");
          await sleep(500);
        });
        await state("phone-preview", async () => {
          await s.button("Preview");
          await until(() => p.has('[data-slot="preview"] canvas, [data-slot="preview"] img'), 5000, "the picture");
        });
        await state(
          "phone-save-all",
          async () => {
            await s.button("Contents");
            await s.button("Save all…");
          },
          () => p.escape(),
        );
        await state("phone-deleted", async () => {
          await p.press('input[aria-label="Filter the files"]');
          await p.send("Input.insertText", { text: "Holiday" });
          await sleep(300);
          await p.press(listed("Files"), "Holiday.png");
          await sleep(500);
        });
        await state("phone-records", async () => {
          await s.button("Contents");
          await p.press('[role="radio"]', "Records");
          await until(() => p.has(listed("Records")), TIMEOUT_MS, "the records");
        });
        await state("phone-record", async () => {
          await p.press(`${listed("Records")}[aria-rowindex="3"]`);
          await until(() => p.has(`${listed("Records")}[aria-selected="true"]`), 5000, "the record chosen");
          await sleep(300);
        });
        await state("phone-hex", async () => {
          await s.button("Hex");
          await p.press('input[aria-label="Go to"]');
          await p.send("Input.insertText", { text: "158/900" });
          await p.key("Enter", "Enter", 13, 0);
          await until(() => p.eval(`document.body.innerText.includes("Record 158/900")`), 5000, "the record");
        });
        await state("phone-die", async () => {
          await s.button("Die");
          await until(() => p.has('[aria-label="Pages"] button'), TIMEOUT_MS, "the pages");
        });
        if (die !== null)
          await state("compare", async () => {
            await s.button("Contents");
            await s.button("Compare with…");
            // a narrow window's menu rises from its foot: pressed once it stands
            await sleep(400);
            await p.press('[role="menu"] [role="menuitem"], [role="dialog"] button', basename(die));
            await until(() => p.has('[aria-label="Files that differ"]'), TIMEOUT_MS, "what differs");
          });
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
