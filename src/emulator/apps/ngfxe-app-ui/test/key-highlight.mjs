// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `key-highlight` scene: a photo key under the pointer lets its figures through its highlight. On the die
// (the 6220's photo), the page dark, a phone made and started: key 5 read at rest, hovered by a mouse and held by its
// button; then on a phone's window (390 x 844, touch) the five-way key's down part held by a finger. Each reading is
// the luminance spread of the key's own pixels inside its outline, 3 px in from its edge, held to the rest's: at least
// `HOVER_FLOOR` hovered and `HELD_FLOOR` held (a translucent tint keeps 1 minus its opacity: the theme's hover tint
// 0.84, its held one 0.58; an opaque fill none). Below a floor the scene fails in words.
//
// The page and the die's import are the harness's (`h`: e2e.mjs's `page`, `importDie`); the driving is drive.mjs's.
import { sleep } from "../../../../../tools/browser/cdp.mjs";
import { pngPixels } from "../../../../../tools/browser/png.mjs";
import { keyCentre, powerOn, spreadAt, untilMachine } from "./drive.mjs";

/** How much of a key's figures its highlight lets through, at least, of their spread at rest: hovered, held. */
export const HOVER_FLOOR = 0.6;
export const HELD_FLOOR = 0.4;
/** The tints' opacities a hovered and a held key's shade shows (the theme's `--hl-hover-fill`, `--hl-press-fill`). */
const HOVER_TINT = 0.16;
const HELD_TINT = 0.42;

/** The scenes (the module's head), over the harness's `h`. */
export function keyHighlightScenes(h) {
  return { test_key_highlight: () => keyHighlight(h) };
}

/** The key `name`'s pixels on the page, the page's expression: its middle, its box, and the points inside its outline
 *  at least 3 px from its edge. */
const OUTLINE = (name) => `(() => {
  const g = document.querySelector('g[data-key=${JSON.stringify(name)}]');
  const hit = g && [...g.children].find((e) => /hit/.test(e.getAttribute("class") || ""));
  if (!hit) return null;
  const r = hit.getBoundingClientRect();
  const m = hit.getScreenCTM().inverse();
  const svg = hit.ownerSVGElement;
  const inside = new Set();
  const pts = [];
  for (let y = Math.ceil(r.top); y < r.bottom; y++)
    for (let x = Math.ceil(r.left); x < r.right; x++) {
      const q = svg.createSVGPoint();
      q.x = x + 0.5;
      q.y = y + 0.5;
      if (hit.isPointInFill(q.matrixTransform(m))) {
        pts.push([x, y]);
        inside.add(x + "," + y);
      }
    }
  const near = [[3, 0], [-3, 0], [0, 3], [0, -3], [2, 2], [-2, 2], [2, -2], [-2, -2]];
  const core = pts.filter(([x, y]) => near.every(([dx, dy]) => inside.has(x + dx + "," + (y + dy))));
  return {
    cx: r.left + r.width / 2,
    cy: r.top + r.height / 2,
    box: { x: Math.floor(r.left), y: Math.floor(r.top), w: Math.ceil(r.width) + 1, h: Math.ceil(r.height) + 1 },
    core,
  };
})()`;

/** What key `name`'s highlight is now (page expression): whether the pointer is over it and it is held, its shade's
 *  computed fill and alpha (1 where the colour has none), the filter its halo is drawn with (its edge's, else its
 *  shade's), and its box. */
const PAINT = (name) => `(() => {
  const g = document.querySelector('g[data-key=${JSON.stringify(name)}]');
  if (!g) return null;
  const kids = [...g.querySelectorAll("*")];
  const of = (re) => kids.find((e) => re.test(e.getAttribute("class") || ""));
  const shade = of(/shade/);
  const edge = of(/edge/);
  const fill = shade ? getComputedStyle(shade).fill : null;
  const slash = fill && /\\/\\s*([\\d.]+)(%?)\\s*\\)$/.exec(fill);
  const rgba = fill && /^rgba\\([^,]+,[^,]+,[^,]+,\\s*([\\d.]+)\\)$/.exec(fill);
  const alpha = fill === null ? null : slash ? Number(slash[1]) / (slash[2] ? 100 : 1) : rgba ? Number(rgba[1]) : 1;
  const r = g.getBoundingClientRect();
  return { hover: g.matches(":hover"), down: g.hasAttribute("data-down"), fill, alpha,
    filter: edge ? getComputedStyle(edge).filter : shade ? getComputedStyle(shade).filter : null,
    box: [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)],
    window: [innerWidth, innerHeight], hovers: matchMedia("(hover: hover)").matches };
})()`;

/** The key's luminance spread (0-255) inside its outline, from a capture of its box. */
async function spreadOf(p, outline) {
  await p.eval("new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok(true))))");
  // the highlight's fade (120 ms; held, 40 ms) over
  await sleep(300);
  const { box, core } = outline;
  const { data } = await p.send("Page.captureScreenshot", {
    format: "png",
    clip: { x: box.x, y: box.y, width: box.w, height: box.h, scale: 1 },
  });
  return spreadAt(pngPixels(Buffer.from(data, "base64")), core, ([x, y]) => [x - box.x, y - box.y]);
}

/** The phone made of the die started and on a while (its photo's keys drawn). */
async function started(p, made) {
  await powerOn(p, 1, made.name);
  await untilMachine(p, (s) => (s?.phone.steps > 2000 ? s : null), "the phone a while on", { guest: 20000 });
  await sleep(2000);
}

/** The scene (this file's head says what it holds). */
async function keyHighlight({ page, importDie }) {
  const readings = {};
  const errors = [];
  const failed = [];
  /** The key's state before its spread is judged: its shade's alpha near `alpha` (the tint's) and the edge's halo on (a
   *  drop shadow), or off where `halo` is false; a state that never took is reported in words. */
  const took = (label, paint, alpha, halo = true) => {
    readings[label] = { ...readings[label], paint };
    const ok =
      paint !== null &&
      paint.alpha !== null &&
      Math.abs(paint.alpha - alpha) <= 0.03 &&
      /drop-shadow/.test(paint.filter ?? "") === halo;
    const as = `its tint (${alpha}) ${halo ? "with" : "without"} its halo`;
    if (!ok) failed.push(`${label}: the key's highlight never showed as ${as}: ${JSON.stringify(paint)}`);
    return ok;
  };
  const judge = (label, spread, rest, floor) => {
    readings[label] = { ...readings[label], spread, rest, floor };
    if (spread === null || rest === null) failed.push(`${label}: no pixels of the key read`);
    else if (spread < floor * rest)
      failed.push(
        `${label}: the key's figures hidden under its highlight: its spread ${spread} against ${rest} at rest, below the floor ${floor} of it`,
      );
  };
  // a mouse's page, dark
  const desk = await page();
  try {
    const p = desk.p;
    await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
    const made = await importDie(p);
    await started(p, made);
    // the key in the window (a pointer outside it hovers nothing)
    await p.eval(`document.querySelector('g[data-key="5"]')?.scrollIntoView({ block: "center" }) ?? true`);
    await sleep(500);
    const outline = await p.eval(OUTLINE("5"));
    if (!outline) throw new Error("no key 5 on the photo");
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 1, y: 1 });
    const rest = await spreadOf(p, outline);
    readings["5-rest"] = { spread: rest, paint: await p.eval(PAINT("5")) };
    await p.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: outline.cx, y: outline.cy });
    const hover = await spreadOf(p, outline);
    if (took("5-hover", await p.eval(PAINT("5")), HOVER_TINT)) judge("5-hover", hover, rest, HOVER_FLOOR);
    const at = { x: outline.cx, y: outline.cy, button: "left", clickCount: 1 };
    await p.send("Input.dispatchMouseEvent", { type: "mousePressed", ...at });
    const held = await spreadOf(p, outline);
    if (took("5-held", await p.eval(PAINT("5")), HELD_TINT)) judge("5-held", held, rest, HELD_FLOOR);
    await p.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...at });
    errors.push(...desk.errors);
  } finally {
    await desk.b.close();
  }
  // a finger's page on a phone's window, dark: the five-way key's down part held
  const phone = await page({ viewport: { width: 390, height: 844, deviceScaleFactor: 1, mobile: true } });
  try {
    const p = phone.p;
    await p.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
    const made = await importDie(p);
    await started(p, made);
    const shell = await p.eval(`document.querySelector("[data-shell]")?.dataset.shell ?? null`);
    readings.shell = shell;
    const outline = await p.eval(OUTLINE("down"));
    if (!outline) throw new Error("no five-way key's down part on the photo");
    const rest = await spreadOf(p, outline);
    readings["down-rest"] = { spread: rest, paint: await p.eval(PAINT("down")) };
    const centre = await keyCentre(p, "down");
    await p.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: centre.x, y: centre.y }] });
    const held = await spreadOf(p, outline);
    // a finger's mark has no halo (Face.module.css, `hover: none`)
    if (took("down-held", await p.eval(PAINT("down")), HELD_TINT, false)) judge("down-held", held, rest, HELD_FLOOR);
    await p.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    errors.push(...phone.errors);
  } finally {
    await phone.b.close();
  }
  return { ok: failed.length === 0 && errors.length === 0, readings, failed, errors };
}
