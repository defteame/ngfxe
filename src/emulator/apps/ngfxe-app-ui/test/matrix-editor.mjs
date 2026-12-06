// SPDX-License-Identifier: MPL-2.0
// The skin editor's tools in the shot matrix (`./matrix.mjs`'s screens `skinEditing`, `skinEditingSvg`,
// `skinEditingPoses` and the Structure panel's `skinStructure`): each tool before its gesture, held in the middle of it
// and after it, on the demo core's curved (`skins=curves`), SVG (`skins=svg`) and two-pose (`skins=poses`) packages, in
// each mode, under a mouse and a finger, at every window. Every shot also runs the editor's detectors
// (`./editor-checks.mjs`). Each state holds that nothing moves under the pointer: the canvas's top, each top-row button
// and tab, and the hint line's height stay as the editor opened; a gesture that moves any fails the matrix.
//
// Absent by design: every tool state on a phone-shaped window (read-only), a hover under a finger, the properties over
// the canvas where both panels fit beside it, a finding's badge where the shape placed leaves none in sight, and on a
// build drawing its marks by the older hooks (no `data-mark`) the newer editor's states.

import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { stripFor } from "../../../../../tools/browser/strips.mjs";
import { click, drag, key, marksOf, MOD, pointer, pressExactly, release, UI } from "./skin-editor-ui.mjs";

/** The row of the curved package's front that the view leaves out, placed by the drawing tools' states. */
const PLACE_ROW = "volup";

/** How long apart the canvas takes two presses to be a double click, milliseconds (its `DOUBLE_MS`). */
const DOUBLE_CLICK_MS = 500;

/** How far a press is led before it is a drag, screen pixels, a finger's (the canvas's `SLOP_PX`); a mouse's is less. */
const FINGER_SLOP_PX = 8;

/** The share of the way from a radius dot to its corner a state leads the dot: under a finger enough to pass the slop
 *  (the dot is 26 px from its corner there, 20 under a mouse), else a short move. */
const dotShare = (d) => (d.finger ? 0.75 : 0.3);

/** The import's fixture for the demo phone's front (600 × 1400): keys 1, 5 and * named, key 11 the phone has not. */
const DEMO_IMPORT_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 1400" width="600" height="1400">
  <rect id="key-1" x="150" y="900" width="80" height="50" rx="8"/>
  <path id="key-5" d="M 260 980 C 280 970 320 970 340 980 L 340 1020 L 260 1020 Z"/>
  <circle id="key-star" cx="190" cy="1200" r="16"/>
  <rect id="key-11" x="10" y="10" width="20" height="20"/>
</svg>
`;

/** Where the canvas and the top row's controls stand, and how tall the hint line is: what no gesture may move. */
const PLACES = `(() => {
  const canvas = document.querySelector('[data-skin-canvas] [role="application"]')?.getBoundingClientRect();
  const controls = [...document.querySelectorAll('[data-skin-top-row] button, [data-skin-top-row] [role="tab"]')]
    .filter((e) => e.getClientRects().length > 0)
    .map((e) => {
      const r = e.getBoundingClientRect();
      return [e.getAttribute("aria-label") || e.textContent.trim(), Math.round(r.x), Math.round(r.y)];
    });
  const hint = document.querySelector("[data-skin-hint]")?.getBoundingClientRect();
  return JSON.stringify({
    canvas: canvas === undefined ? null : Math.round(canvas.top),
    controls,
    hint: hint === undefined ? null : Math.round(hint.height),
  });
})()`;

/** What moved since `home` (the editor as opened): the canvas's top, a top-row control, the hint line's height; a
 *  gesture that moved any fails the matrix. */
async function nothingMoved(d, home, what) {
  const now = JSON.parse(await d.ctx.page.eval(PLACES));
  const moved = now.controls
    .filter(([name, x, y]) => {
      const was = home.controls.find(([n]) => n === name);
      return was !== undefined && (was[1] !== x || was[2] !== y);
    })
    .map(([name]) => name);
  if (now.canvas !== home.canvas) d.lost(`${what}: the canvas moved ${String(now.canvas - home.canvas)} px`);
  if (moved.length > 0) d.lost(`${what}: the top row's ${moved.join(", ")} moved`);
  if (now.hint !== home.hint)
    d.lost(`${what}: the hint line ${String(home.hint)} px tall, then ${String(now.hint)} px`);
}

/** Runs `fn` with the checklist's rows shown, as `./skin-editor-ui.mjs`'s `withRows` does, through the matrix's driver.
 */
async function withRows(d, fn) {
  const shown = () => d.has("section[data-skin-checklist]");
  if ((await shown()) || !(await d.has(UI.showChecklist))) return fn();
  await d.press(UI.showChecklist);
  await d.wait("section[data-skin-checklist]", 5000);
  try {
    return await fn();
  } finally {
    // shown over the canvas: closed again (a row press may have closed it already); in its column: folded again
    if (await d.has(UI.checklistOver)) await d.press(UI.showChecklist);
    else if (await d.has(UI.foldChecklist)) await d.press(UI.foldChecklist);
  }
}

/** Home's Skins page: the bar's Skin editor pressed (the bar keeps it in sight at every width). Where that button is
 *  missing or out of sight, the palette's Skin editor command opens the page, and the missing button is said among the
 *  page's errors, so the run fails on it but its screens are still shot. */
export async function skinsPage(d) {
  await d.wait('button[data-product="AB-12"]');
  const tool = 'button[aria-label="Skin editor"]';
  if ((await d.enabled(tool)) !== null) await d.press(tool);
  else {
    const at = `${d.ctx.screen}__${d.ctx.size}__${d.ctx.pointer}__${d.ctx.mode}`;
    d.ctx.errors.push(`${at}: no Skin editor button in sight in Home's bar (${tool}): Skins opened by the palette`);
    await d.command("Skin editor");
  }
  await d.wait("#ngfxe-skins-h", 10000);
}

/** Opens the editor on demo package `id` (the flag on, library state `skins`): its canvas, picture and first check in.
 *  Returns whether it is read-only (a phone-shaped window) and whether it draws the newer marks (`data-mark` once a
 *  key's points show). */
async function openOn(d, skins, id) {
  await d.go({ "flag.skins.editor": "on", skins });
  await skinsPage(d);
  if (!(await d.has(`[data-skin-package="${id}"]`))) return null;
  await d.press(`[data-skin-package="${id}"] button`, "Edit");
  await d.wait('[role="application"]', 10000);
  await d.wait("[data-skin-canvas] image", 5000);
  // the core's check in: the checklist's mark, or the top row's when the checklist is folded to its rail
  await d.wait(`section[data-skin-checklist][data-checked], ${UI.checked}`, 5000);
  const readOnly = await d.has("[data-read-only]");
  let five = false;
  if (!readOnly) {
    const row = await withRows(d, async () => {
      const r = await d.ctx.page.eval(
        `document.querySelector('[data-skin-checklist] [role="treeitem"][aria-label$=", placed"][data-row^="key:"]')?.getAttribute("aria-label") ?? null`,
      );
      if (r !== null) {
        await d.reveal(`[role="treeitem"][aria-label="${r}"]`);
        await d.press(`[role="treeitem"][aria-label="${r}"]`);
      }
      return r;
    });
    if (row !== null) {
      await d.press(UI.tool("A"));
      five = await d.has("[data-handles] [data-mark]");
      await d.press(UI.tool("V"));
      await d.escape();
      // the view part's tree back at its top, as the editor opens: the probe's press scrolled its key into sight (the
      // tree's foot under a finger at 1180), which every later state would have shot
      await d.ctx.page.eval(`(() => {
        let s = document.querySelector('[data-skin-checklist] [role="tree"]');
        while (s && !/auto|scroll/.test(getComputedStyle(s).overflowY)) s = s.parentElement;
        if (s) s.scrollTop = 0;
        return true;
      })()`);
    }
  }
  // the mirror off: a one-shape gesture's state works on that shape alone (the mirror's states turn it on)
  if (!readOnly) await mirrorTo(d, false);
  const home = JSON.parse(await d.ctx.page.eval(PLACES));
  return { readOnly, five, home };
}

/** The mirror on or off as `on` asks (its button, `M`). */
async function mirrorTo(d, on) {
  const now = await d.ctx.page.eval(
    `document.querySelector(${JSON.stringify(UI.mirror)})?.getAttribute("aria-pressed") ?? null`,
  );
  if (now === null) d.lost("no mirror's button");
  if ((now === "true") !== on) await d.press(UI.mirror);
}

/** The states' gates: read-only windows have no tools, a finger hovers nothing, and the newer editor's states are
 *  absent from an older-editor build. */
function gates(d, at) {
  return (name, { hover = false, newer = null } = {}, f) =>
    d.state(name, async () => {
      if (at.readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      if (hover && d.finger) d.absent("a finger hovers nothing: what a press would take shows under a mouse");
      if (newer !== null && !at.five) d.absent(`this build's editor draws its marks by the older hooks: ${newer}`);
      // from the fitted view (0): an earlier state may have zoomed (undo does not take the view back)
      await d.ctx.page.eval(`document.querySelector(${JSON.stringify(UI.canvas)})?.focus() ?? true`);
      await d.key("0", "Digit0", 48);
      await f();
      await nothingMoved(d, at.home, name);
    });
}

/** The pointer the window has. */
const kindOf = (d) => (d.finger ? "touch" : "mouse");

/** A point of the canvas a fraction across and down (screen). */
async function canvasAt(d, fx, fy) {
  const r = JSON.parse(
    await d.ctx.page.eval(
      `JSON.stringify(document.querySelector(${JSON.stringify(UI.canvas)}).getBoundingClientRect())`,
    ),
  );
  return { x: r.x + r.width * fx, y: r.y + r.height * fy };
}

/** A point of the picture a fraction across and down its box on screen: where a drawing tool's points land (a point off
 *  the picture is held to its edge). */
async function pictureAt(d, fx, fy) {
  const r = JSON.parse(
    await d.ctx.page.eval(
      `JSON.stringify(document.querySelector(${JSON.stringify(UI.picture)}).getBoundingClientRect())`,
    ),
  );
  return { x: r.x + r.width * fx, y: r.y + r.height * fy };
}

/** Whether a press at `q` lands on the bare canvas (no panel over it) and takes no shape (a mouse's hover). */
async function clearAt(d, q) {
  const own = await d.ctx.page.eval(
    `document.querySelector(${JSON.stringify(UI.canvas)})?.contains(document.elementFromPoint(${String(q.x)}, ${String(q.y)})) ?? false`,
  );
  if (!own || d.finger) return own;
  await pointer(d.ctx.page, "mouse", "move", q);
  await sleep(80);
  return !(await d.has('[data-preview="hover"]'));
}

/** The key `name` selected from its row and brought into view (Shift+2), its ref. */
async function selectKey(d, name) {
  await withRows(d, async () => {
    await d.reveal(UI.placed(name));
    await d.press(UI.placed(name));
  });
  await d.ctx.page.eval(`document.querySelector(${JSON.stringify(UI.canvas)})?.focus() ?? true`);
  await d.key("@", "Digit2", 50, MOD.shift);
  // one zoom step back: the frame Shift+2 gives fills the canvas to its corners, under the bars
  await d.key("-", "Minus", 189);
  await sleep(400);
  const ref = await d.ctx.page.eval(`document.querySelector("[data-selected]")?.getAttribute("data-selected") ?? null`);
  if (ref === null) d.lost(`${name} not selected from its row`);
  return ref;
}

/** Zooms out a step at a time (−, five at most) until keys `a` and `b` both lie in the room the canvas's bars leave;
 *  returns whether they do. */
async function pairInView(d, a, b) {
  const inView = () =>
    d.ctx.page.eval(`(() => {
      const c = document.querySelector(${JSON.stringify(UI.canvas)})?.getBoundingClientRect();
      if (!c) return false;
      // the room the bars leave: the strip and the bar above the canvas, the zoom bar below it
      const bars = [...document.querySelectorAll("[data-canvas-bar]")].map((e) => e.getBoundingClientRect());
      const left = Math.max(c.left, ...bars.filter((r) => r.height > r.width).map((r) => r.right));
      const top = Math.max(c.top, ...bars.filter((r) => r.width >= r.height && r.top < c.top + c.height / 2).map((r) => r.bottom));
      const bottom = Math.min(c.bottom, ...bars.filter((r) => r.width >= r.height && r.top >= c.top + c.height / 2).map((r) => r.top));
      return ${JSON.stringify([a, b])}.every((n) => {
        const r = document.querySelector('[data-shape][data-name="' + n + '"]')?.getBoundingClientRect();
        return r !== undefined && r.left >= left && r.right <= c.right && r.top >= top && r.bottom <= bottom;
      });
    })()`);
  for (let i = 0; i < 5 && !(await inView()); i++) {
    await d.ctx.page.eval(`document.querySelector(${JSON.stringify(UI.canvas)})?.focus() ?? true`);
    await d.key("-", "Minus", 189);
    await sleep(300);
  }
  return inView();
}

/** A tool armed from the strip by its letter; lost where the strip has no such tool. */
async function armTool(d, letter) {
  if (!(await d.has(UI.tool(letter)))) d.lost(`no tool ${letter} on the strip`);
  await d.press(UI.tool(letter));
}

/** The `role` mark of shape `ref` (`point`, `tip`, `radius`), the `n`-th (0: the first); lost where there is none. */
async function markOf(d, ref, role, n = 0) {
  const m = (await marksOf(d.ctx.page, ref)).filter((x) => x.role === role)[n];
  if (m === undefined) d.lost(`${ref} shows no ${role} mark`);
  return m;
}

/** A gesture held mid-way: pressed at `from`, led to `to`, not let go; its undo lets go and takes the step back (Escape
 *  gives a held drag up; Ctrl+Z where it was let go after all). */
async function hold(d, from, to, mods = MOD.ctrl) {
  const p = d.ctx.page;
  const kind = kindOf(d);
  await drag(p, from, to, { kind, mods, hold: true });
  d.undo(async () => {
    await d.escape();
    await release(p, to, { kind, mods });
    if (await p.eval(`document.querySelector('button[aria-label="Undo"]')?.getAttribute("aria-disabled") === "false"`))
      await key(p, "z", MOD.ctrl);
    if (kind === "mouse") await pointer(p, "mouse", "move", { x: 0, y: 0 });
  });
}

/** A gesture made whole: pressed at `from`, led to `to` and let go; its undo takes the step back. */
async function made(d, from, to, mods = MOD.ctrl) {
  const p = d.ctx.page;
  await drag(p, from, to, { kind: kindOf(d), mods });
  d.undo(async () => {
    await key(p, "z", MOD.ctrl);
    await d.escape();
  });
}

/** The pointer over `at` and left there (a mouse's hover), its undo moving it off. */
async function hoverAt(d, at) {
  const p = d.ctx.page;
  await pointer(p, "mouse", "move", at, MOD.ctrl);
  await sleep(200);
  d.undo(() => pointer(p, "mouse", "move", { x: 0, y: 0 }));
}

/** Points armed on key `name`, its first point selected (its handles shown). Its ref. */
async function pointsOn(d, name, point = 0) {
  const ref = await selectKey(d, name);
  await armTool(d, "A");
  d.undo(async () => {
    await d.escape();
    await d.press(UI.tool("V"));
    await d.escape();
  });
  await click(d.ctx.page, await markOf(d, ref, "point", point), { kind: kindOf(d) });
  // past the canvas's double-click time (500 ms) before the state's own press: a press within it near the click (6 px
  // for a mouse, 24 for a finger; a radius dot is 20 px from its corner, 26 under a finger) would be a double-click
  await sleep(DOUBLE_CLICK_MS + 100);
  return ref;
}

/** Place on the row `PLACE_ROW` (the Pen armed by it, else by its letter): placing until Escape. A row already placed
 *  shows that in place of its Place and is left as it is. */
async function placing(d, letter = "P") {
  await withRows(d, async () => {
    if (await d.has(`[data-node="name:key:${PLACE_ROW}"][data-placing]`)) return;
    await d.reveal(UI.place(PLACE_ROW));
    if (!(await d.has(UI.place(PLACE_ROW)))) d.lost(`no Place on ${PLACE_ROW}'s row`);
    await d.press(UI.place(PLACE_ROW));
  });
  d.undo(async () => {
    await d.escape();
    await d.escape();
  });
  const armed = await d.ctx.page.eval(
    `document.querySelector(${JSON.stringify(UI.tool(letter))})?.getAttribute("aria-pressed") === "true"`,
  );
  if (!armed) await armTool(d, letter);
}

/** Where the drawing tools draw: four corners of a 36 px square on the picture, each on the bare canvas (at a tablet's
 *  width the strip lies over the picture's left), the first of a few spots tried round the picture. */
async function drawSpot(d) {
  for (const [fx, fy] of [
    [0.85, 0.3],
    [0.15, 0.3],
    [0.85, 0.6],
    [0.5, 0.97],
    [0.5, 0.03],
  ]) {
    const c = await pictureAt(d, fx, fy);
    const pts = [
      [-18, -18],
      [18, -18],
      [18, 18],
      [-18, 18],
    ].map(([dx, dy]) => ({ x: c.x + dx, y: c.y + dy }));
    const own = await d.ctx.page.eval(
      `${JSON.stringify(pts)}.every((q) => document.querySelector(${JSON.stringify(UI.canvas)})?.contains(document.elementFromPoint(q.x, q.y)))`,
    );
    if (own) return pts;
  }
  return d.lost("no spot of the picture clear of the panels to draw on");
}

/** The Pen's three points clicked (or tapped) on the canvas's left, Ctrl held; returns where they were. */
async function threePoints(d) {
  const at = (await drawSpot(d)).slice(0, 3);
  for (const q of at) {
    if (d.finger) {
      await pointer(d.ctx.page, "touch", "down", q);
      await pointer(d.ctx.page, "touch", "up", q);
    } else {
      await pointer(d.ctx.page, "mouse", "move", q, MOD.ctrl);
      await pointer(d.ctx.page, "mouse", "down", q, MOD.ctrl);
      await pointer(d.ctx.page, "mouse", "up", q, MOD.ctrl);
    }
    await sleep(120);
  }
  return at;
}

/** The tools on the curved package: the Pen, Points (a point, a handle, a side, a radius dot), the mirror, the
 *  marquee, Box and Ellipse, Reshape, Delete, and the zoom at 64×. */
export async function skinEditing(d) {
  const at = await openOn(d, "curves", "demo-curves");
  if (at === null) d.lost("no demo-curves package in the library at skins=curves");
  const st = gates(d, at);
  const p = d.ctx.page;

  // — the Pen —
  await st("skin-editor-pen-armed", {}, async () => {
    await placing(d);
    await d.shot("skin-editor-pen-armed");
  });
  await st("skin-editor-pen-mid", {}, async () => {
    await placing(d);
    await threePoints(d);
    if (!d.finger) await pointer(p, "mouse", "move", (await drawSpot(d))[3], MOD.ctrl);
    await d.shot("skin-editor-pen-mid", { pointer: !d.finger });
  });
  await st("skin-editor-pen-close", { hover: true, newer: "the close ring" }, async () => {
    await placing(d);
    const pts = await threePoints(d);
    await pointer(p, "mouse", "move", pts[0], MOD.ctrl);
    await d.wait(UI.closeRing, 5000);
    await d.shot("skin-editor-pen-close", { pointer: true });
  });
  /** The Pen's shape closed on its fourth point, placing the row (undone after the state). */
  const penClosed = async () => {
    await placing(d);
    const pts = await threePoints(d);
    const fourth = (await drawSpot(d))[3];
    for (const q of [fourth, pts[0]]) {
      await pointer(p, kindOf(d), "down", q, MOD.ctrl);
      await pointer(p, kindOf(d), "up", q, MOD.ctrl);
      await sleep(150);
    }
    d.undo(() => key(p, "z", MOD.ctrl));
    await withRows(d, () => d.wait(UI.placed(PLACE_ROW), 5000));
  };
  await st("skin-editor-pen-closed", {}, async () => {
    await penClosed();
    await d.shot("skin-editor-pen-closed");
  });
  // the check's badge the closed shape leaves on the picture, as a strip of its states (`./matrix-states.mjs`): at
  // rest, under the pointer, with the keyboard's focus and held
  await st("skin-editor-finding-badge", {}, async () => {
    await penClosed();
    await until(() => d.has("[data-finding-badge]"), 3000, "a finding's badge").catch(() => null);
    const s = await stripFor(p, d.win, "[data-finding-badge]");
    if (s === null) d.absent("no finding's badge in sight in this window: the shape placed leaves none on the picture");
    d.keepStrip("skin-editor-finding-badge", s);
  });

  // — Points: a point, a handle, a side, a radius dot; each before, held, and after —
  await st("skin-editor-point-selected", {}, async () => {
    await pointsOn(d, "5");
    await d.shot("skin-editor-point-selected");
  });
  await st("skin-editor-point-hover", { hover: true }, async () => {
    const ref = await pointsOn(d, "5");
    await hoverAt(d, await markOf(d, ref, "point", 1));
    await d.shot("skin-editor-point-hover", { pointer: true });
  });
  await st("skin-editor-point-drag", {}, async () => {
    const ref = await pointsOn(d, "5");
    const m = await markOf(d, ref, "point", 1);
    await hold(d, m, { x: m.x + 10, y: m.y + 4 });
    await d.shot("skin-editor-point-drag", { pointer: !d.finger });
  });
  await st("skin-editor-point-after", {}, async () => {
    const ref = await pointsOn(d, "5");
    const m = await markOf(d, ref, "point", 1);
    await made(d, m, { x: m.x + 10, y: m.y + 4 });
    await d.shot("skin-editor-point-after");
  });
  await st("skin-editor-handle-hover", { hover: true }, async () => {
    const ref = await pointsOn(d, "5");
    await hoverAt(d, await markOf(d, ref, "tip"));
    await d.shot("skin-editor-handle-hover", { pointer: true });
  });
  await st("skin-editor-handle-drag", {}, async () => {
    const ref = await pointsOn(d, "5");
    const m = await markOf(d, ref, "tip");
    await hold(d, m, { x: m.x + 6, y: m.y - 8 });
    await d.shot("skin-editor-handle-drag", { pointer: !d.finger });
  });
  await st("skin-editor-handle-after", {}, async () => {
    const ref = await pointsOn(d, "5");
    const m = await markOf(d, ref, "tip");
    await made(d, m, { x: m.x + 6, y: m.y - 8 });
    await d.shot("skin-editor-handle-after");
  });
  /** The middle of the side between points 3 and 4 of key 0 (its sides straight), on the screen. */
  const sideOf = async () => {
    const ref = await pointsOn(d, "0", 3);
    const [a, b] = [await markOf(d, ref, "point", 3), await markOf(d, ref, "point", 4)];
    return { ref, at: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 } };
  };
  await st("skin-editor-side-hover", { hover: true }, async () => {
    const { at: m } = await sideOf();
    await hoverAt(d, m);
    await d.shot("skin-editor-side-hover", { pointer: true });
  });
  await st("skin-editor-side-bend", {}, async () => {
    const { at: m } = await sideOf();
    await hold(d, m, { x: m.x - 20, y: m.y });
    await d.shot("skin-editor-side-bend", { pointer: !d.finger });
  });
  await st("skin-editor-side-after", {}, async () => {
    const { at: m } = await sideOf();
    await made(d, m, { x: m.x - 20, y: m.y });
    await d.shot("skin-editor-side-after");
  });
  await st("skin-editor-radius-hover", { hover: true }, async () => {
    const ref = await pointsOn(d, "lsk");
    await hoverAt(d, await markOf(d, ref, "radius"));
    await d.shot("skin-editor-radius-hover", { pointer: true });
  });
  await st("skin-editor-radius-drag", {}, async () => {
    const ref = await pointsOn(d, "lsk");
    const [dot, corner] = [await markOf(d, ref, "radius"), await markOf(d, ref, "point")];
    const k = dotShare(d);
    await hold(d, dot, { x: dot.x + (corner.x - dot.x) * k, y: dot.y + (corner.y - dot.y) * k });
    if (at.five) await d.wait(UI.radiusReadout, 5000);
    await d.shot("skin-editor-radius-drag", { pointer: !d.finger });
  });
  await st("skin-editor-radius-after", {}, async () => {
    const ref = await pointsOn(d, "lsk");
    const [dot, corner] = [await markOf(d, ref, "radius"), await markOf(d, ref, "point")];
    const k = dotShare(d);
    await made(d, dot, { x: dot.x + (corner.x - dot.x) * k, y: dot.y + (corner.y - dot.y) * k });
    await d.shot("skin-editor-radius-after");
  });

  // — the mirror: a pair's ghost while a point of 4 moves; a pair that does not answer, its words —
  await st("skin-editor-mirror-ghost", { newer: "the mirror's ghosts" }, async () => {
    await mirrorTo(d, true);
    d.undo(() => mirrorTo(d, false));
    const ref = await pointsOn(d, "4");
    // the view zoomed out until key 6, where the ghost is drawn, is in it beside key 4
    if (!(await pairInView(d, "4", "6"))) d.lost("keys 4 and 6 not both in view at any zoom tried");
    const m = await markOf(d, ref, "point");
    // led past a finger's slop: a shorter press is a tap, which moves nothing and draws no ghost
    await hold(d, m, { x: m.x + FINGER_SLOP_PX * 2, y: m.y });
    await d.wait(UI.ghost, 5000);
    await d.shot("skin-editor-mirror-ghost", { pointer: !d.finger });
  });
  await st("skin-editor-mirror-unanswering", { newer: "a pair written as its partner's mirror image" }, async () => {
    await mirrorTo(d, true);
    d.undo(() => mirrorTo(d, false));
    const ref = await pointsOn(d, "0");
    const m = await markOf(d, ref, "point");
    // a drag (under a finger, past its slop)
    await made(d, m, { x: m.x + (d.finger ? FINGER_SLOP_PX * 1.5 : 4), y: m.y });
    await until(
      () => p.eval(`/not symmetric/.test(document.querySelector("[data-skin-hint]")?.textContent ?? "") || null`),
      5000,
      "the hint saying the shape is not symmetric",
    ).catch(() => d.lost("no words for a shape that is not symmetric"));
    await d.shot("skin-editor-mirror-unanswering", { said: true });
  });

  // — the structure: a key clicked on the canvas has its row selected and in sight; a locked list's click reported;
  // in mirror mode, the selected key's partner's row marked —
  /** The canvas's shape of the curved package's key `name` (`key:4`). */
  const keyOnCanvas = async (name) => {
    const ref = await p.eval(
      `document.querySelector(${JSON.stringify(`[data-skin-canvas] [data-shape^="key:"][data-name="${name}"]`)})?.getAttribute("data-shape") ?? null`,
    );
    if (ref === null) d.lost(`no key ${name} on the canvas`);
    const b = JSON.parse(
      await p.eval(`JSON.stringify(document.querySelector(${JSON.stringify(UI.shape(ref))}).getBoundingClientRect())`),
    );
    return { ref, at: { x: b.x + b.width / 2, y: b.y + b.height / 2 } };
  };
  /** The keys' list locked or let go: its lock, or under a finger its ⋯ menu's. */
  const lockKeys = (on) =>
    withRows(d, async () => {
      const own = await p.eval(
        `(document.querySelector(${JSON.stringify(UI.lock("keys"))})?.getClientRects().length ?? 0) > 0`,
      );
      if (own) await d.press(UI.lock("keys"));
      else {
        await d.press('button[aria-label="More for Keys"]');
        await d.press('[role="menuitem"]', on ? "Lock Keys" : "Unlock Keys");
      }
    });
  await st("skin-editor-structure-reveal", { newer: "the structure" }, async () => {
    if (!(await d.has("section[data-skin-checklist]")))
      d.absent("the structure folded to its rail at this window: shown, it stands over the canvas a click is made on");
    const seven = await keyOnCanvas("7");
    await click(p, seven.at, { kind: kindOf(d) });
    d.undo(() => d.escape());
    await d.wait(`${UI.treeRow(`shape:${seven.ref}`)}[aria-selected="true"]`, 5000);
    await d.shot("skin-editor-structure-reveal");
  });
  await st("skin-editor-structure-locked", { newer: "the structure" }, async () => {
    await lockKeys(true);
    d.undo(() => lockKeys(false));
    const seven = await keyOnCanvas("7");
    await click(p, seven.at, { kind: kindOf(d) });
    await until(
      () => p.eval(`/Keys are locked/.test(document.querySelector("[data-skin-hint]")?.textContent ?? "") || null`),
      5000,
      "the hint saying the keys are locked",
    ).catch(() => d.lost("no words for a click on a locked list's key"));
    await d.shot("skin-editor-structure-locked", { said: true });
  });
  await st("skin-editor-structure-partner", { newer: "the structure" }, async () => {
    await mirrorTo(d, true);
    d.undo(() => mirrorTo(d, false));
    await selectKey(d, "4");
    d.undo(() => d.escape());
    const marked = await withRows(d, () => d.has(UI.partnerRow));
    if (!marked) d.lost("key 4 selected in mirror mode: no partner's row marked");
    await withRows(d, () => d.shot("skin-editor-structure-partner"));
  });

  // — Select's marquee, held and let go —
  const marqueeFrom = async () => {
    // the picture's corners first (the checkerboard round the phone), then the canvas's middle band
    for (const [at, fx, fy] of [
      [pictureAt, 0.01, 0.01],
      [pictureAt, 0.99, 0.01],
      [pictureAt, 0.01, 0.99],
      [canvasAt, 0.45, 0.04],
    ]) {
      const q = await at(d, fx, fy);
      if (await clearAt(d, q)) return q;
    }
    return d.lost("no spot of the canvas clear of every shape to start a marquee from");
  };
  await st("skin-editor-marquee", { newer: "Select's marquee" }, async () => {
    await armTool(d, "V");
    const from = await marqueeFrom();
    await hold(d, from, await canvasAt(d, 0.6, 0.7), 0);
    await d.wait(UI.marquee, 5000);
    await d.shot("skin-editor-marquee", { pointer: !d.finger });
  });
  await st("skin-editor-marquee-after", { newer: "Select's marquee" }, async () => {
    await armTool(d, "V");
    const from = await marqueeFrom();
    await drag(p, from, await canvasAt(d, 0.6, 0.7), { kind: kindOf(d) });
    d.undo(() => d.escape());
    await d.shot("skin-editor-marquee-after");
  });

  // — Box and Ellipse, placing the row: armed, held, let go —
  for (const [letter, tool] of [
    ["U", "box"],
    ["E", "ellipse"],
  ]) {
    await st(`skin-editor-${tool}-armed`, {}, async () => {
      await placing(d, letter);
      await d.shot(`skin-editor-${tool}-armed`);
    });
    await st(`skin-editor-${tool}-mid`, {}, async () => {
      await placing(d, letter);
      const spot = await drawSpot(d);
      await hold(d, spot[0], spot[2]);
      await d.shot(`skin-editor-${tool}-mid`, { pointer: !d.finger });
    });
    await st(`skin-editor-${tool}-after`, {}, async () => {
      await placing(d, letter);
      const spot = await drawSpot(d);
      await made(d, spot[0], spot[2]);
      await d.shot(`skin-editor-${tool}-after`);
    });
  }

  // — Reshape (W) on key 5: armed over its outline, held, let go —
  const reshapeOn = async () => {
    const ref = await selectKey(d, "5");
    await armTool(d, "W");
    d.undo(async () => {
      await d.press(UI.tool("V"));
      await d.escape();
    });
    const at = JSON.parse(
      await p.eval(`(() => {
        const e = document.querySelector('[data-selected="${ref}"]') ?? document.querySelector('[data-shape="${ref}"]');
        if (!e) return "null";
        const q = e.getPointAtLength(e.getTotalLength() / 4);
        const m = e.getScreenCTM();
        return JSON.stringify({ x: m.a * q.x + m.c * q.y + m.e, y: m.b * q.x + m.d * q.y + m.f });
      })()`),
    );
    if (at === null) d.lost(`${ref}'s outline not drawn under Reshape`);
    return at;
  };
  await st("skin-editor-reshape-armed", { newer: "Reshape" }, async () => {
    const m = await reshapeOn();
    if (!d.finger) await hoverAt(d, m);
    await d.shot("skin-editor-reshape-armed", { pointer: !d.finger });
  });
  await st("skin-editor-reshape-mid", { newer: "Reshape" }, async () => {
    const m = await reshapeOn();
    await hold(d, m, { x: m.x + 6, y: m.y + 6 });
    await d.shot("skin-editor-reshape-mid", { pointer: !d.finger });
  });
  await st("skin-editor-reshape-after", { newer: "Reshape" }, async () => {
    const m = await reshapeOn();
    await made(d, m, { x: m.x + 6, y: m.y + 6 });
    await d.shot("skin-editor-reshape-after");
  });

  // — Delete: key 5 taken out, its row offering Place —
  await st("skin-editor-delete-after", {}, async () => {
    await selectKey(d, "5");
    await d.key("Delete", "Delete", 46);
    d.undo(() => key(p, "z", MOD.ctrl));
    await withRows(d, () => d.wait(UI.place("5"), 5000));
    await d.shot("skin-editor-delete-after");
  });

  // — the properties shown over the canvas from their rail, where the window is too narrow for both panels: the
  // checklist left standing, the selection whole in the room the panel leaves —
  await st("skin-editor-properties-over", {}, async () => {
    if (!(await d.has(UI.showProperties)))
      d.absent("both panels stand beside the canvas at this width: neither is shown over it");
    await selectKey(d, "5");
    await d.press(UI.showProperties);
    await d.wait(UI.closeProperties, 5000);
    d.undo(() => d.press(UI.closeProperties));
    await sleep(300);
    await d.shot("skin-editor-properties-over");
  });

  // — the zoom at 64× about key 5's middle: the picture's pixels as squares on a raster picture —
  await st("skin-editor-zoom-64", { newer: "the zoom to 64:1" }, async () => {
    await selectKey(d, "5");
    d.undo(() => d.press("button", "Fit"));
    const zoom = async () =>
      Number(await p.eval(`document.querySelector(${JSON.stringify(UI.canvas)})?.getAttribute("data-zoom")`)) || 0;
    for (let i = 0; i < 40 && (await zoom()) < 64; i++) await d.press('button[aria-label="Zoom in"]');
    if ((await zoom()) < 64) d.lost(`Zoom in stopped at ${String(await zoom())}:1, not 64:1`);
    await d.shot("skin-editor-zoom-64");
  });
}

/** The SVG package (`skins=svg`): its view, and the zoom at 64× (a vector drawn sharp, no pixel grid). */
export async function skinEditingSvg(d) {
  const at = await openOn(d, "svg", "demo-svg");
  if (at === null) {
    if (await d.has("[data-skin-package]")) d.absent("no SVG package in this build's demo core");
    d.lost("no library at skins=svg");
  }
  const st = gates(d, at);
  await d.state("skin-editor-svg", async () => {
    if (!at.five) d.absent("this build's editor draws its marks by the older hooks: SVG pictures");
    await d.shot("skin-editor-svg");
  });
  await st("skin-editor-zoom-64-svg", { newer: "SVG pictures" }, async () => {
    d.undo(() => d.press("button", "Fit"));
    for (let i = 0; i < 40; i++) {
      const z = Number(
        await d.ctx.page.eval(`document.querySelector(${JSON.stringify(UI.canvas)})?.getAttribute("data-zoom")`),
      );
      if (z >= 64) break;
      await d.press('button[aria-label="Zoom in"]');
    }
    await d.shot("skin-editor-zoom-64-svg");
  });
  await st("skin-editor-import-preview", { newer: "the import of outlines from an SVG" }, async () => {
    await d.press(UI.more);
    await d.press('[role="menuitem"]', "Import outlines from SVG…");
    await d.wait(UI.importFile, 5000);
    // Cancel, the dialog's footer button: everything left as it was
    d.undo(() => pressExactly(d.ctx.page, UI.importFooter, "Cancel", kindOf(d)));
    const file = fixtureFile(DEMO_IMPORT_SVG);
    const { root } = await d.ctx.page.send("DOM.getDocument", { depth: 1 });
    const { nodeId } = await d.ctx.page.send("DOM.querySelector", { nodeId: root.nodeId, selector: UI.importFile });
    await d.ctx.page.send("DOM.setFileInputFiles", { nodeId, files: [file] });
    await d.wait(UI.importRow, 10000);
    await d.wait(UI.importPreview, 5000);
    await d.shot("skin-editor-import-preview");
  });
}

/** The two-pose package (`skins=poses`): its views named by side and pose in the breadcrumb's menu, a pose's view,
 *  its moves' rows. */
export async function skinEditingPoses(d) {
  const at = await openOn(d, "poses", "demo-poses");
  if (at === null) {
    if (await d.has("[data-skin-package]")) d.absent("no two-pose package in this build's demo core");
    d.lost("no library at skins=poses");
  }
  /** The front's view in pose `pose` alone (its words name that pose and not the other, in either order:
   *  `Open · Front`, `Front, open`), chosen from the breadcrumb's menu by the window's pointer. */
  const poseTab = async (pose, other) => {
    await d.press(UI.viewCrumb);
    await d.wait(UI.viewItem, 5000);
    const at = JSON.parse(
      await d.ctx.page.eval(`JSON.stringify((() => {
        const e = [...document.querySelectorAll(${JSON.stringify(UI.viewItem)})].find((x) => {
          const t = x.textContent.toLowerCase();
          return t.includes("front") && t.includes(${JSON.stringify(pose)}) && !t.includes(${JSON.stringify(other)});
        });
        const r = e?.getBoundingClientRect();
        return r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 };
      })())`),
    );
    if (at === null) d.lost(`no view of the front ${pose} in the breadcrumb's menu`);
    await click(d.ctx.page, at, { kind: kindOf(d) });
    await sleep(300);
  };
  await d.state("skin-editor-pose-tabs", async () => {
    if (!at.five) d.absent("this build's editor draws its marks by the older hooks: views by side and pose");
    await d.press(UI.viewCrumb);
    await d.wait(UI.viewItem, 5000);
    d.undo(() => d.escape());
    const views = await d.ctx.page.eval(
      `[...document.querySelectorAll(${JSON.stringify(UI.viewItem)})].map((e) => e.textContent.trim()).join(" | ")`,
    );
    if (!/open/i.test(views) || !/closed/i.test(views)) d.lost(`the breadcrumb's views name no pose: ${views}`);
    await d.shot("skin-editor-pose-tabs");
  });
  await d.state("skin-editor-pose-open", async () => {
    if (!at.five) d.absent("this build's editor draws its marks by the older hooks: views by side and pose");
    await poseTab("open", "closed");
    d.undo(() => poseTab("closed", "open"));
    await d.shot("skin-editor-pose-open");
  });
}

/** A row of a Structure panel tree, where a press takes it: the row's own line (its `li` also holds its children), by
 *  node (`package`, `look:0`, `view:0/1`, `list:0/0/key`, `shape:key:4`). */
const rowOf = (node) => `[data-node="${node}"] > div`;

/** The Structure panel on the page: shown from its rail where a narrow window folds it (its undo folding it again);
 *  elsewhere as it stands. */
async function structureShown(d) {
  if (await d.has("section[data-skin-structure]")) return;
  if (!(await d.has(UI.showChecklist))) d.lost("no Structure panel, nor its rail");
  await d.press(UI.showChecklist);
  await d.wait("section[data-skin-structure]", 5000);
  d.undo(async () => {
    if (await d.has(UI.checklistOver)) await d.escape();
    else if (await d.has(UI.foldChecklist)) await d.press(UI.foldChecklist);
  });
}

/** The properties on the page: shown over the canvas from their rail where a narrow window folds them (their undo
 *  closing them); elsewhere as they stand. */
async function propertiesShown(d) {
  if (!(await d.has(UI.showProperties))) return;
  await d.press(UI.showProperties);
  await d.wait(UI.closeProperties, 5000);
  d.undo(() => d.press(UI.closeProperties));
}

/** A menu opened by a press of `sel` (a row's ⋯, the add-look +, a crumb), waited for; its undo shuts it. */
async function menuOf(d, sel, text = "") {
  await d.reveal(sel);
  await d.press(sel, text);
  await d.wait('[role="menu"]', 5000);
  d.undo(() => d.escape());
}

/** A dialog opened from a menu's item `item` (the menu opened by `menu`), waited for by `hook`; its undo its Cancel. */
async function dialogOf(d, menu, item, hook) {
  await d.reveal(menu);
  await d.press(menu);
  await d.wait('[role="menu"]', 5000);
  await d.press('[role="menuitem"], [role="menuitemradio"]', item);
  await d.wait(hook, 5000);
  d.undo(() => pressExactly(d.ctx.page, '[role="dialog"] button, [role="alertdialog"] button', "Cancel", kindOf(d)));
}

/** The Structure panel (`skins=curves`: one picture look of four views): the package tree and view part, the
 *  breadcrumb's menus, each row's menus and the dialogs they open (each cancelled), a delete asked first, a look
 *  renamed in place, a list hidden and locked, the mirror partner marked, the panel folded to its rail; the properties
 *  as each row selects them; a look made generic asked first, a view duplicated as another side, a key renamed (each
 *  cancelled); two looks (Grey duplicated, undone after), a look's row dragged over the other's (a mouse's), a generic
 *  look added and shown. */
export async function skinStructure(d) {
  const at = await openOn(d, "curves", "demo-curves");
  if (at === null) d.lost("no demo-curves package in the library at skins=curves");
  const st = gates(d, at);
  const p = d.ctx.page;
  const tree = "[data-skin-package-tree]";
  const look = `${tree} ${rowOf("look:0")}`;
  const front = `${tree} ${rowOf("view:0/0")}`;
  const lookMore = `${look} button[aria-label^="More for "]`;
  const viewMore = (v) => `${tree} ${rowOf(`view:0/${String(v)}`)} button[aria-label^="More for "]`;
  const keys = rowOf("list:0/0/key");
  /** The view shown again from its row, the package's selection let go (a state's undo). */
  const backToFront = () => d.undo(() => d.press(front));
  /** A state whose change moves the editor's layout by design (another look shown: the crumbs' words; a generic look:
   *  no canvas), so not held to the layout at home; undone like any. */
  const changing = (name, f) =>
    d.state(name, async () => {
      if (at.readOnly) d.absent("a phone-sized window shows the skin read-only: no tools");
      await f();
    });

  await st("skin-structure-open", {}, async () => {
    await structureShown(d);
    await d.shot("skin-structure-open");
  });
  // a row's press: the package's selects it, the properties its details; a look's shows it, the properties its fields
  await st("skin-structure-package", {}, async () => {
    await structureShown(d);
    await d.press(`${tree} ${rowOf("package")}`);
    backToFront();
    await d.wait('[role="treeitem"][data-node="package"][aria-selected="true"]', 5000);
    await propertiesShown(d);
    await d.shot("skin-structure-package");
  });
  await st("skin-structure-look", {}, async () => {
    await structureShown(d);
    await d.press(look);
    backToFront();
    await propertiesShown(d);
    await d.wait("[data-look-fields]", 5000);
    await d.shot("skin-structure-look");
  });
  // the menus: the package's ⋯, a look's ⋯, a view's ⋯, the keys' list's ⋯, the breadcrumb's two
  await st("skin-structure-add-look", {}, async () => {
    await structureShown(d);
    await menuOf(d, `${tree} ${rowOf("package")} button[aria-label^="More for "]`);
    await d.shot("skin-structure-add-look");
  });
  await st("skin-structure-look-menu", {}, async () => {
    await structureShown(d);
    await menuOf(d, lookMore);
    await d.shot("skin-structure-look-menu");
  });
  await st("skin-structure-view-menu", {}, async () => {
    await structureShown(d);
    await menuOf(d, viewMore(0));
    await d.shot("skin-structure-view-menu");
  });
  // a list's ⋯: its eye, its lock and its next name to place
  await st("skin-structure-list-menu", {}, async () => {
    await structureShown(d);
    await menuOf(d, `${keys} button[aria-label="More for Keys"]`);
    await d.shot("skin-structure-list-menu");
  });
  await st("skin-structure-crumb-look", {}, async () => {
    await menuOf(d, 'button[data-crumb="look"]');
    await d.shot("skin-structure-crumb-look");
  });
  await st("skin-structure-crumb-view", {}, async () => {
    await menuOf(d, 'button[data-crumb="view"]');
    await d.shot("skin-structure-crumb-view");
  });
  // the dialogs, each cancelled: a picture look added, a view added, outlines copied, a view's delete asked first
  // (Front places keys)
  await st("skin-structure-add-picture-look", {}, async () => {
    await structureShown(d);
    await dialogOf(
      d,
      `${tree} ${rowOf("package")} button[aria-label^="More for "]`,
      "Picture look from a file",
      "[data-add-picture-look]",
    );
    await d.shot("skin-structure-add-picture-look");
  });
  await st("skin-structure-add-view", {}, async () => {
    await structureShown(d);
    await dialogOf(d, lookMore, "Add view", "[data-add-view]");
    await d.shot("skin-structure-add-view");
  });
  await st("skin-structure-copy-outlines", {}, async () => {
    await structureShown(d);
    await dialogOf(d, viewMore(1), "Copy outlines from", "[data-copy-outlines]");
    await d.shot("skin-structure-copy-outlines");
  });
  await st("skin-structure-delete-asked", {}, async () => {
    await structureShown(d);
    await dialogOf(d, viewMore(0), "Delete view", "[data-ask-first]");
    await d.shot("skin-structure-delete-asked");
  });
  // a look renamed in place: its row's field, Escape putting it back
  await st("skin-structure-rename", {}, async () => {
    await structureShown(d);
    await d.reveal(lookMore);
    await d.press(lookMore);
    await d.wait('[role="menu"]', 5000);
    await d.press('[role="menuitem"]', "Rename");
    await d.wait(`${tree} input[aria-label="The look's title"]`, 5000);
    d.undo(() => d.escape());
    await d.shot("skin-structure-rename");
  });
  // the keys' list hidden and locked: by its eye and its lock under a mouse, by its ⋯ under a finger
  await st("skin-structure-list-hidden", {}, async () => {
    await structureShown(d);
    // from the list's ⋯, or where a mouse shows it, the glyph after its words that undoes a state (Show, Unlock)
    const act = async (words) => {
      if (await d.has(`${keys} button[aria-label="${words}"]`)) await d.press(`${keys} button[aria-label="${words}"]`);
      else {
        await d.press(`${keys} button[aria-label="More for Keys"]`);
        await d.wait('[role="menu"]', 5000);
        await d.press('[role="menuitem"]', words);
      }
      await sleep(250);
    };
    await act("Hide Keys");
    d.undo(() => act("Show Keys"));
    await act("Lock Keys");
    d.undo(() => act("Unlock Keys"));
    await d.wait('[role="treeitem"][data-node="list:0/0/key"][aria-label*="hidden"][aria-label*="locked"]', 5000);
    await d.shot("skin-structure-list-hidden");
  });
  // the selection's mirror partner marked in the view's tree: key 4 selected under the mirror, 6 its partner
  await st("skin-structure-partner", {}, async () => {
    await structureShown(d);
    await mirrorTo(d, true);
    d.undo(() => mirrorTo(d, false));
    await d.reveal(UI.placed("4"));
    await d.press(UI.placed("4"));
    d.undo(() => d.escape());
    await d.wait('[role="treeitem"][data-partner]', 5000);
    await d.shot("skin-structure-partner");
  });
  // the panel folded to its rail by hand, where it stands as a column
  await st("skin-structure-folded", {}, async () => {
    if (!(await d.has(UI.foldChecklist))) d.absent("the Structure panel stands on its rail at this width already");
    await d.press(UI.foldChecklist);
    // shown again, the structure takes its column back (at 820 the properties go back to their rail)
    d.undo(() => d.press(UI.showChecklist));
    await d.wait(UI.showChecklist, 5000);
    await d.shot("skin-structure-folded");
  });
  // the structure's other dialogs, each cancelled: a look made generic asked first (its views, outlines and pictures
  // would go), a view duplicated as another side, a key given another of its list's names
  await st("skin-structure-kind-asked", {}, async () => {
    await structureShown(d);
    await dialogOf(d, lookMore, "Generic look", "[data-ask-first]");
    await d.shot("skin-structure-kind-asked");
  });
  await st("skin-structure-duplicate-view", {}, async () => {
    await structureShown(d);
    await dialogOf(d, viewMore(0), "Duplicate as another side", "[data-duplicate-view]");
    await d.shot("skin-structure-duplicate-view");
  });
  await st("skin-structure-rename-shape", {}, async () => {
    await structureShown(d);
    await dialogOf(d, '[data-skin-checklist] button[aria-label="More for 1"]', "Rename", "[data-rename-shape]");
    await d.shot("skin-structure-rename-shape");
  });
  /** A second look, Grey duplicated from its ⋯ (shown, its row selected); its undo Undo's press. */
  const duplicated = async () => {
    await d.reveal(lookMore);
    await d.press(lookMore);
    await d.wait('[role="menu"]', 5000);
    await d.press('[role="menuitem"]', "Duplicate");
    d.undo(() => d.press(UI.undo));
    await d.wait(`${tree} [data-node="look:1"]`, 5000);
  };
  // two looks: the package's tree with Grey's copy shown and selected, its fields in the properties
  await changing("skin-structure-two-looks", async () => {
    await structureShown(d);
    await duplicated();
    await propertiesShown(d);
    await d.wait("[data-look-fields]", 5000);
    await d.shot("skin-structure-two-looks");
  });
  // a look's row dragged by a mouse over the other look's: the drop line where it would go (dropped there, the move
  // undone)
  await changing("skin-structure-drop-line", async () => {
    if (d.finger) d.absent("a look's row is dragged by a mouse; under a finger its menu moves it");
    await structureShown(d);
    await duplicated();
    const middle = (sel) =>
      p.eval(
        `JSON.stringify((() => { const r = document.querySelector(${JSON.stringify(sel)})?.getBoundingClientRect(); return r ? { x: r.x + r.width * 0.4, y: r.y + r.height / 2 } : null; })())`,
      );
    // the copy's row (selected) dragged over Grey's upper half: the line drawn before Grey, on a row not selected
    const a = JSON.parse(await middle(`${tree} ${rowOf("look:1")}`));
    const b = JSON.parse(await middle(look));
    if (a === null || b === null) d.lost("no look rows to drag between");
    const to = { x: a.x, y: b.y - 6 };
    const order = () =>
      p.eval(
        `[...document.querySelectorAll('${tree} [data-node^="look:"]')].map((e) => e.getAttribute("aria-label")).join(" | ")`,
      );
    const was = await order();
    await drag(p, a, to, { hold: true });
    d.undo(async () => {
      await release(p, to);
      await sleep(300);
      if ((await order()) !== was) await d.press(UI.undo);
    });
    await d.wait("[data-drop]", 5000);
    await d.shot("skin-structure-drop-line", { pointer: true });
  });
  // a generic look added from the package's ⋯, shown from its row: the canvas's words, its colours in the properties
  await changing("skin-structure-generic", async () => {
    await structureShown(d);
    await menuOf(d, `${tree} ${rowOf("package")} button[aria-label^="More for "]`);
    await d.press('[role="menuitem"]', "Generic look");
    d.undo(() => d.press(UI.undo));
    await d.wait(`${tree} [data-node="look:1"]`, 5000);
    await d.press(`${tree} ${rowOf("look:1")}`);
    // Grey shown again from its row (the generic look's showing folded its views), then its Front
    d.undo(async () => {
      await d.press(look);
      await sleep(250);
      await d.press(front);
    });
    await propertiesShown(d);
    await d.wait("[data-look-colours]", 5000);
    await d.shot("skin-structure-generic");
  });
}

/** The import's fixture written to a file of the system's temporary folder (once a run). */
let fixture = null;
function fixtureFile(text) {
  if (fixture !== null) return fixture;
  fixture = join(mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-matrix-import-")), "front.svg");
  writeFileSync(fixture, text);
  return fixture;
}
