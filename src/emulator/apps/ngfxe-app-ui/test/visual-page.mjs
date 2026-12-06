// SPDX-License-Identifier: MPL-2.0
// The visual detectors (`./visual-checks.mjs`) over a page already served (such as the firmware studio's, which the shot
// matrix does not drive), in each theme and mode: findings by rule, each with the element and what is wrong.
//
//   node test/visual-page.mjs --url URL [--themes default] [--modes dark,light] [--size 1440x900]
//        [--finger] [--rules surface,…] [--wait SELECTOR]
//
// - `--themes`: set before the page loads (`ngfxe.ui-theme`); each line names the theme the page wore. A theme other
//   than the default exists only where every theme was built (`NGFXE_UI_THEMES=all`). `--modes`: the mode
//   (`ngfxe.mode`). Each pair gets a fresh browser.
// - `--size`: the window, CSS pixels; `--finger`: a phone's touch at twice the pixels, else a mouse.
// - `--rules`: report only these rules; `--wait`: what the page shows once ready (`body > *` by default).
//
// Exits 1 on any finding.

import { launch, openPage, sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { VISUAL_CHECKS } from "./visual-checks.mjs";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : dflt;
};
const url = opt("--url");
if (!url) {
  console.error(
    "usage: node test/visual-page.mjs --url URL [--themes …] [--modes …] [--size WxH] [--finger] [--rules …]",
  );
  process.exit(2);
}
const themes = opt("--themes", "default").split(",");
const modes = opt("--modes", "dark,light").split(",");
const [width, height] = opt("--size", "1440x900").split("x").map(Number);
const finger = args.includes("--finger");
const rules = opt("--rules") ? new Set(opt("--rules").split(",")) : null;
const ready = opt("--wait", "body > *");
const MOUSE = "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";

let said = 0;
for (const theme of themes) {
  for (const mode of modes) {
    const b = await launch({ args: [`--window-size=${width},${height}`, ...(finger ? [] : [MOUSE])] });
    try {
      const p = await openPage(b.cdp, "about:blank");
      if (finger) {
        await p.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
        await p.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 2, mobile: true });
      }
      await p.send("Page.addScriptToEvaluateOnNewDocument", {
        source: `try { localStorage.setItem("ngfxe.mode", ${JSON.stringify(mode)}); localStorage.setItem("ngfxe.ui-theme", ${JSON.stringify(theme)}); } catch {}`,
      });
      await p.send("Page.navigate", { url });
      await until(() => p.eval(`!!document.querySelector(${JSON.stringify(ready)}) || null`), 30000, ready);
      await p.eval("document.fonts.ready.then(() => true)");
      await sleep(800);
      const found = JSON.parse(await p.eval(VISUAL_CHECKS)).filter((f) => !rules || rules.has(f.rule));
      const shown = await p.eval(
        `document.documentElement.dataset.uiTheme ?? document.documentElement.getAttribute("data-theme") ?? "?"`,
      );
      console.log(`${theme} (${shown}), ${mode}: ${found.length} finding(s)`);
      for (const f of found) console.log(`  ${f.rule}: ${f.el} — ${f.detail}`);
      said += found.length;
    } finally {
      await b.close();
    }
  }
}
process.exit(said > 0 ? 1 : 0);
