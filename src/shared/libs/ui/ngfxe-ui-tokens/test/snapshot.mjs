// SPDX-License-Identifier: MPL-2.0
// The computed-token snapshot: what a theme change must leave alone, read from the page. Headless Chrome
// (tools/browser/cdp.mjs) opens a page (by default the app's kit gallery) and, in each mode, each density, at a
// desktop's and a phone's width, under reduced motion and under each hue, reads every custom property at the root and
// 45 computed-style properties of every element, with transitions finished, animations held at their start and fonts
// loaded. `--compare` checks that every value of the first snapshot is the same in the second (colours in OKLab), a
// renamed token mapped by `--map old=new,…`; tokens only the second has are listed, or skipped with `--ignore-new`.
//
//   node test/snapshot.mjs --url URL --out DIR [--path /?core=demo&view=kit] [--ready SELECTOR] [--no-hues] [--shots]
//   node test/snapshot.mjs --compare BEFORE/snap.json AFTER/snap.json [--map --a=--b,…] [--ignore-new]
//
// The baselines are kept outside the repository.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { launch, openPage, sleep, until } from "../../../../../../tools/browser/cdp.mjs";

const args = process.argv.slice(2);
const opt = (k, d) => {
  const i = args.indexOf(k);
  return i >= 0 ? args[i + 1] : d;
};

/** The modes: the attribute's value, and the system's scheme it is read under. */
const MODES = [
  { id: "dark", attr: "dark", scheme: "light" },
  { id: "light", attr: "light", scheme: "dark" },
  { id: "system-dark", attr: "system", scheme: "dark" },
  { id: "system-light", attr: "system", scheme: "light" },
];
const DENSITIES = [null, "compact", "comfortable"];
const VIEWPORTS = [
  { id: "1440", width: 1440, height: 900, mobile: false },
  { id: "390", width: 390, height: 844, mobile: true },
];
const HUES = ["blue", "violet", "emerald", "amber", "rose", "graphite"];

/** The computed properties read of every element. */
const PROPS = [
  "color",
  "background-color",
  "background-image",
  "border-top-color",
  "border-right-color",
  "border-bottom-color",
  "border-left-color",
  "border-top-width",
  "border-bottom-width",
  "border-left-width",
  "border-right-width",
  "border-top-left-radius",
  "border-bottom-right-radius",
  "box-shadow",
  "outline-color",
  "outline-width",
  "outline-offset",
  "font-family",
  "font-size",
  "line-height",
  "font-weight",
  "letter-spacing",
  "text-transform",
  "width",
  "height",
  "min-height",
  "min-width",
  "padding-top",
  "padding-right",
  "padding-bottom",
  "padding-left",
  "margin-top",
  "margin-right",
  "margin-bottom",
  "margin-left",
  "opacity",
  "gap",
  "transition-duration",
  "transition-timing-function",
  "z-index",
  "fill",
  "stroke",
  "stroke-width",
  "accent-color",
  "color-scheme",
];

/** Transitions run to their end, animations held at their start: a read is the steady state. */
const SETTLE = `(() => { for (const a of document.getAnimations()) { if (a.constructor.name === "CSSTransition") a.finish(); else { a.pause(); a.currentTime = 0; } } return true; })()`;

const DUMP = `(() => {
  const root = document.documentElement;
  const cs = getComputedStyle(root);
  const vars = {};
  for (let i = 0; i < cs.length; i++) { const n = cs[i]; if (n.startsWith("--")) vars[n] = cs.getPropertyValue(n).trim(); }
  const props = ${JSON.stringify(PROPS)};
  const path = (el) => { const p = []; while (el && el !== document.body) { const par = el.parentElement; p.unshift(el.tagName.toLowerCase() + ":" + (par ? [...par.children].indexOf(el) : 0)); el = par; } return p.join("/"); };
  const els = {};
  for (const el of document.body.querySelectorAll("*")) {
    const s = getComputedStyle(el);
    const o = {};
    for (const k of props) o[k] = s.getPropertyValue(k);
    for (const pe of ["::before", "::after"]) { const ps = getComputedStyle(el, pe); if (ps.content && ps.content !== "none") for (const k of ["background-color", "width", "height", "inset", "box-shadow", "opacity"]) o[pe + k] = ps.getPropertyValue(k); }
    els[path(el)] = o;
  }
  return { vars, els };
})()`;

async function take() {
  const base = opt("--url", "http://127.0.0.1:5885");
  const out = opt("--out");
  if (!out) throw new Error("--out DIR");
  mkdirSync(out, { recursive: true });
  const ready = opt("--ready", "[data-board='comfortable']");
  const shots = args.includes("--shots");
  const mouse =
    "--blink-settings=primaryPointerType=4,availablePointerTypes=4,primaryHoverType=2,availableHoverTypes=2";
  const { cdp, close } = await launch({ args: ["--window-size=1440,900", mouse, "--force-device-scale-factor=1"] });
  const result = {};
  try {
    const p = await openPage(cdp, `${base}${opt("--path", "/?core=demo&view=kit")}`);
    await until(() => p.eval(`!!document.querySelector(${JSON.stringify(ready)})`), 30000, "the page");
    const settle = async () => {
      await p.eval("document.fonts.ready.then(() => true)");
      await sleep(120);
      await p.eval(SETTLE);
      await sleep(60);
      await p.eval(SETTLE);
    };
    const put = (mode, density, hue) =>
      p.eval(`(() => { const r = document.documentElement; r.dataset.mode = ${JSON.stringify(mode)};
        ${density ? `r.dataset.density = ${JSON.stringify(density)};` : "delete r.dataset.density;"}
        ${hue ? `r.dataset.hue = ${JSON.stringify(hue)};` : ""} return true; })()`);
    for (const vp of VIEWPORTS) {
      await p.send("Emulation.setDeviceMetricsOverride", { ...vp, deviceScaleFactor: 1 });
      for (const m of MODES)
        for (const d of DENSITIES)
          for (const rm of ["no-preference", "reduce"]) {
            if (rm === "reduce" && (d !== null || vp.id !== "1440")) continue;
            await p.send("Emulation.setEmulatedMedia", {
              features: [
                { name: "prefers-color-scheme", value: m.scheme },
                { name: "prefers-reduced-motion", value: rm },
              ],
            });
            await put(m.attr, d, null);
            await settle();
            result[`${vp.id}.${m.id}.${d ?? "auto"}${rm === "reduce" ? ".reduced" : ""}`] = await p.eval(DUMP);
            if (shots && d === null && rm === "no-preference" && (m.id === "dark" || m.id === "light")) {
              const h = await p.eval("document.documentElement.scrollHeight");
              await p.send("Emulation.setDeviceMetricsOverride", {
                ...vp,
                height: Math.min(h, 12000),
                deviceScaleFactor: 1,
              });
              await settle();
              const { data } = await p.send("Page.captureScreenshot", { format: "png" });
              writeFileSync(join(out, `page-${vp.id}-${m.id}.png`), Buffer.from(data, "base64"));
              await p.send("Emulation.setDeviceMetricsOverride", { ...vp, deviceScaleFactor: 1 });
            }
          }
    }
    if (!args.includes("--no-hues")) {
      await p.send("Emulation.setDeviceMetricsOverride", { ...VIEWPORTS[0], deviceScaleFactor: 1 });
      await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
      for (const hue of HUES)
        for (const m of ["dark", "light"]) {
          await put(m, null, hue);
          await settle();
          result[`hue.${hue}.${m}`] = { vars: (await p.eval(DUMP)).vars, els: {} };
        }
    }
    writeFileSync(join(out, "snap.json"), JSON.stringify(result));
    console.log(`snapshot: ${Object.keys(result).length} variants in ${out}`);
  } finally {
    await close();
  }
}

/** A value as compared: spaces folded, colours in OKLab to 4 places. */
function norm(v) {
  const r4 = (x) => (Math.round(Number(x) * 1e4) / 1e4).toString();
  const l = (s) => (s.endsWith("%") ? Number(s.slice(0, -1)) / 100 : Number(s));
  return v
    .replace(/\s+/g, " ")
    .trim()
    .replace(/oklch\(([-\d.e]+%?) ([-\d.e]+) ([-\d.e]+)( \/ [\d.]+%?)?\)/g, (_, L, c, h, a) => {
      const rad = (Number(h) * Math.PI) / 180;
      return `oklab(${r4(l(L))} ${r4(Number(c) * Math.cos(rad))} ${r4(Number(c) * Math.sin(rad))}${a ?? ""})`;
    })
    .replace(
      /oklab\(([-\d.e]+%?) ([-\d.e]+) ([-\d.e]+)( \/ [\d.]+%?)?\)/g,
      (_, L, a, b, al) => `oklab(${r4(l(L))} ${r4(a)} ${r4(b)}${al ?? ""})`,
    )
    .replace(/-0(?=[ )])/g, "0");
}

function compare() {
  const at = args.indexOf("--compare");
  const [fa, fb] = [args[at + 1], args[at + 2]];
  const map = new Map(
    (opt("--map", "") || "")
      .split(",")
      .filter(Boolean)
      .map((s) => s.split("=")),
  );
  const ignoreNew = args.includes("--ignore-new");
  const A = JSON.parse(readFileSync(fa, "utf8"));
  const B = JSON.parse(readFileSync(fb, "utf8"));
  const seen = new Map();
  const note = (k, s) => seen.set(s, [...(seen.get(s) ?? []), k]);
  for (const k of Object.keys(A)) {
    if (!B[k]) {
      note(k, "variant missing");
      continue;
    }
    const [va, vb] = [A[k].vars, B[k].vars];
    for (const [n0, v] of Object.entries(va)) {
      const n = map.get(n0) ?? n0;
      if (!(n in vb)) note(k, `var ${n0} missing (as ${n})`);
      else if (norm(vb[n]) !== norm(v)) note(k, `var ${n}: ${v} -> ${vb[n]}`);
    }
    if (!ignoreNew)
      for (const n of Object.keys(vb)) {
        const back = [...map].find(([, to]) => to === n)?.[0] ?? n;
        if (!(back in va)) note(k, `var ${n} new = ${vb[n]}`);
      }
    for (const [p, sa] of Object.entries(A[k].els)) {
      const sb = B[k].els[p];
      if (!sb) {
        note(k, `element ${p} missing`);
        continue;
      }
      for (const [prop, v] of Object.entries(sa))
        if (norm(sb[prop] ?? "") !== norm(v)) note(k, `element ${p} ${prop}: ${v} -> ${sb[prop]}`);
    }
    for (const p of Object.keys(B[k].els)) if (!A[k].els[p]) note(k, `element ${p} new`);
  }
  for (const [s, ks] of seen)
    console.log(`${s}  [${ks.length}: ${ks.slice(0, 4).join(", ")}${ks.length > 4 ? ", …" : ""}]`);
  console.log(`snapshot --compare: ${seen.size} differences`);
  if (seen.size > 0) process.exitCode = 1;
}

if (args.includes("--compare")) compare();
else await take();
