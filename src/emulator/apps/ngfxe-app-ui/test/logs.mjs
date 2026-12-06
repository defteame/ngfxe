// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's scenes of the running phone's Logs section (given the page opener and the download folder).

import { readFileSync } from "node:fs";

import { until } from "../../../../../tools/browser/cdp.mjs";
import { click, menuSection, powerOn, stop } from "./drive.mjs";

/** The Logs section on a desktop's window and a fresh profile, the demo machine printing the hardware models' checks a
 *  phone's wake-ups raise (`?core=demo&checks=1`: a register's contract check three times a wake-up, its value moving,
 *  and a reserved hole's read once). With *Developer lines* off (a switch above the log), none of those lines shows and
 *  the switch's note counts them. Switched on, each kind shows once (the register's checks under their first line with
 *  how many more are like it, their values listed on demand; the hole's read once), the note goes, and the switch is
 *  kept in this browser. Save writes every line as printed, those included, none collapsed. */
export async function quietLogs({ url, page, downloads }) {
  const at = new URL(url);
  at.search = "?core=demo&checks=1";
  const { b, p, errors } = await page({ at: at.href });
  const dl = await downloads(b);
  try {
    await p.send("Emulation.setDeviceMetricsOverride", {
      width: 1440,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await powerOn(p, 1);
    await menuSection(p, "logs");
    const facts = () =>
      p.eval(`(() => {
        const log = document.querySelector("[data-log]");
        const rows = [...(log?.querySelectorAll("[data-log-line]") ?? [])];
        const sw = document.querySelector("[data-log-dev-switch]");
        const text = log?.textContent ?? "";
        return {
          rows: rows.length,
          checks: rows.filter((r) => r.textContent.startsWith("[L1c]")).length,
          holes: rows.filter((r) => r.textContent.startsWith("[reg]")).length,
          devText: text.includes("[L1c]") || text.includes("[reg]"),
          more: log?.querySelector("[data-log-more]")?.textContent ?? null,
          hidden: document.querySelector("[data-log-hidden]")?.textContent ?? null,
          on: sw?.getAttribute("aria-checked") === "true",
          kept: localStorage.getItem("ngfxe.log.developer"),
          above: !!sw && !!log && sw.getBoundingClientRect().bottom <= log.getBoundingClientRect().top,
        };
      })()`);
    const hiddenOf = (f) =>
      Number((/^([\d,]+) developer lines? hidden/.exec(f.hidden ?? "")?.[1] ?? "0").replace(/,/g, ""));
    // two wake-ups at least: six of the register's checks and the hole's read, all hidden
    const off = await until(
      async () => {
        const f = await facts();
        return hiddenOf(f) >= 7 ? f : null;
      },
      30000,
      "the developer lines hidden",
    );
    await click(p, "[data-log-dev-switch]", "");
    const on = await until(
      async () => {
        const f = await facts();
        return f.on && f.checks > 0 ? f : null;
      },
      5000,
      "the developer lines shown",
    );
    const more = Number((/^and ([\d,]+) more like it$/.exec(on.more ?? "")?.[1] ?? "0").replace(/,/g, ""));
    await click(p, "[data-log-more]", "");
    const values = await until(
      () => p.eval(`document.querySelectorAll("[data-log-values] li").length || null`),
      5000,
      "the values listed",
    );
    await click(p, "[data-log-save]", "Save");
    const saved = readFileSync(await dl.wait(".txt"), "utf8").split("\n");
    const savedChecks = saved.filter((l) => l.startsWith("[L1c] ")).length;
    const savedHoles = saved.filter((l) => l.startsWith("[reg] ")).length;
    await stop(p);
    return {
      ok:
        errors.length === 0 &&
        // off by default: no developer lines in the log, the count shown
        !off.on &&
        off.kept === null &&
        off.above &&
        !off.devText &&
        off.checks === 0 &&
        off.holes === 0 &&
        off.rows > 0 &&
        /^[\d,]+ developer lines hidden$/.test(off.hidden ?? "") &&
        // on: each kind once, the register's with how many more are like it; the switch kept
        on.on &&
        on.kept === "on" &&
        on.checks === 1 &&
        on.holes === 1 &&
        on.hidden === null &&
        more >= 5 &&
        values >= 2 &&
        // Save: every line as printed, none collapsed
        savedChecks >= more + 1 &&
        savedHoles === 1,
      off,
      on,
      more,
      values,
      saved: { lines: saved.length, checks: savedChecks, holes: savedHoles },
      errors,
    };
  } finally {
    dl.remove();
    await b.close();
  }
}
