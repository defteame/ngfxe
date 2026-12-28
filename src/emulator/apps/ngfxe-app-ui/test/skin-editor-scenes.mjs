// SPDX-License-Identifier: MPL-2.0
// The skin editor's scenes, one tool and gesture each, for both drivers (e2e.mjs in the browser, desktop-e2e.mjs in the
// desktop app), on the 6220's built-in package (rh-20, its grey front) unless named. Each drives the editor as a person
// does, through the hooks `./skin-editor-ui.mjs` names, and checks the file (the package saved as a copy, exported by
// the host's way, its `skin.json` read) and the screen (the marks, the hint line, the top row's words, the live region,
// the cursor, Undo's step, and where the canvas and the picture stand frame to frame). Each returns
// `{ ok, checks, pending, steps, shots, findings }`: `checks` each named check and whether it held (with what was seen
// where not); `pending` the file checks an older-schema package cannot answer, not run; `shots` the screens kept where
// the driver names a folder (`env.shots`), with the editor detectors' findings (`./editor-checks.mjs`) in `findings`.
//
// The editor's rules they hold: the committed outline is the last preview drawn (within 0.5 screen px); a smooth point
// stays smooth; the selection is kept; nothing moves under the pointer; one gesture is one named undo step; nothing is
// refused in silence.
//
// The scenes:
// - `skin-editor-pen-polygon`: key 1 deleted, Place, four clicks and a click on the first point: four corners at the
//   clicks, the hint at each step, no handle, the chain on to key 2, one undo step.
// - `skin-editor-pen-smooth`: three clicks and two press-drags, Enter: the dragged points smooth by the smooth rule; no
//   jump at release.
// - `skin-editor-pen-toggle`: a point switched by a double-click while drawing, another with Points after the close.
// - `skin-editor-point-drag`: lsk's top right corner dragged 8 px (Ctrl held): that point moved, the radii kept.
// - `skin-editor-handle-drag`: key `up`'s smooth point's out-handle dragged: the in-handle in line, its length kept.
// - `skin-editor-side-bend`: a straight side dragged 6 px out: a cubic under the pointer.
// - `skin-editor-side-beside-round`: lsk's top side bent: its two top corners written as their tangent points.
// - `skin-editor-radius`: lsk's radius dot dragged in, to 0, then `]`.
// - `skin-editor-delete`: a point of key 5, then key 5.
// - `skin-editor-mirror-mode`: mirror on; key 4's point, radius dot, side and handle dragged and a nudge: key 6 answers
//   each, one undo step each.
// - `skin-editor-mirror-delete`: mirror on, key 4 deleted: 4 and 6 gone; Place on both; undone.
// - `skin-editor-undo-all`: five gestures undone and redone.
// - `skin-editor-select`: a marquee over keys 1-3, Shift-click 4, an Alt-marquee over 2.
// - `skin-editor-place-chain`: keys 4 and 6 taken out, Place 4 under the mirror: both drawn, the chain past 6.
// - `skin-editor-place-chip`: keys 4 and 6 taken out, the mirror off: Place 4's chip (its words, Skip and Stop), N
//   skipping it, 4 drawn, the chain on to 6 and Ctrl+D putting the last outline there (one step, said); the checklist's
//   filter (a match, none said, Escape) and its tree's keys (Up and Down between rows, Left to the list, Right to its
//   first row).
// - `skin-editor-snapping`: key 4 dragged near key 5, then again with Ctrl held.
// - `skin-editor-nudges`: arrows 1 px, Shift 10 px, Alt 0.1 px; a run of nudges one step.
// - `skin-editor-zoom`: to 64× at a point, a pan, back: the point stays under the pointer, marks keep their size.
// - `skin-editor-touch`: under a finger: a corner tapped, a smooth point press-dragged, a double-tap, the steppers.
// - `skin-editor-save-reopen`: an edit saved as a copy and opened again: the same rings and canvas.
// - `skin-editor-import-svg`: outlines imported from an SVG: the named replaced, the rest kept, the refused named.
// - `skin-editor-export-svg`: the outlines exported as an SVG drawing (key 1's in it, no picture): the browser's
//   download, or where the host's save dialog was answered (the view's name proposed, the Downloads folder first),
//   the line saying the folder and the name.
// - `skin-editor-structure`: on the demo's curved package, the structure and the canvas select each other, each
//   bringing the other into sight; locked keys take no click and say so; in mirror mode a row marks its partner's.
// - `skin-poses`: the two-pose demo phone opened and closed by its moves.
// - `skin-svg`: the SVG demo package on the phone and in the editor, a key placed; a refused SVG said in words.
// - `skin-structure-select`, `-keys`, `-lists`, `-menus`, `-panels`, `-changes`: the Structure panel on the curved
//   package: rows and canvas selecting each other, its trees' keys, a list hidden, locked and placed from, every menu
//   and dialog, a rename in place, the panels folded and shown, and the structure's changes (looks and views added,
//   duplicated, moved, renamed and deleted, outlines copied, a key renamed), each undone.
// - `skin-editor-marks`: a selected key's marks on the fronts of five built-in packages on the three grounds: contrast
//   and casings (`./editor-checks.mjs`), a shot of each.
// - `skin-editor-frames`: a point dragged a frame at a time on the largest view (rh-37's front): no frame over 25 ms
//   once the drag runs.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { deflateRawSync } from "node:zlib";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { editorChecks, pixelsApart } from "./editor-checks.mjs";
import {
  arm,
  backToSkins,
  builtIn,
  canvasCrop,
  click,
  doubleClick,
  drag,
  drawnD,
  exported,
  focusCanvas,
  frameTimes,
  frames,
  key,
  markAt,
  marksOf,
  MOD,
  nearestOn,
  openEditor,
  pathGap,
  pointer,
  pressExactly,
  pressOn,
  release,
  saveCopy,
  says,
  selectRow,
  showView,
  toPicture,
  toScreen,
  UI,
  undoStep,
  viewMoved,
  withRows,
} from "./skin-editor-ui.mjs";
import { zipMembers } from "./skin-library.mjs";
import { gap, kinkDeg, outlinesOf, pointOf, smoothHandles, tangentPoints, viewOf } from "./skin-rings.mjs";

/** The package the scenes edit, and its view. */
const PKG = "rh-20";

/** The words the editor says. */
const SAY = {
  pen: "Pen · click: a corner · drag: a smooth point · click the first point or Enter: close",
  close: "Click: close the outline",
  placed: /^Key 1 placed · next: .+ · A: edit it/,
  point: /Drag: move point \d+ · double-click: smooth/,
  side: "Drag: bend · Shift+L: straight",
  radius: "Drag: round the corner · [ ]: step",
  cap: "(maximum)",
  unsaved: "Unsaved changes",
};

/** How far a committed outline may stand from the last preview drawn, screen pixels (no jump on release). */
const JUMP_PX = 0.5;

/** How far a written number may stand from where a gesture put it: half a hundredth's rounding, and as much again. */
const FILE_PX = 0.011;

/** How far key 6 may stand from key 4's mirror image in the page's own frame, picture pixels. */
const MIRROR_PX = 0.2;

/** How many pixels two crops of one canvas may differ by (the matrix's own allowance). */
const CROP_PIXELS = 16;

/** The hundredth a writer rounds a number to. */
const h2 = (v) => Math.round(v * 100) / 100;

/** A scene: its body runs with its own context `c` (the page, the host, the driver's options); `step` notes what was
 *  done, `check` records a check of the screen or file, `five` a check only a /5 file answers (pending on an older
 *  one), `shot` keeps the screen with the editor detectors' findings. Returns the scene's record. */
function scene(name, body) {
  return async (p, host, env = {}) => {
    const r = { ok: false, scene: name, checks: {}, pending: [], steps: [], shots: [], findings: [] };
    let n = 0;
    const c = {
      p,
      host,
      env,
      kind: env.kind ?? "mouse",
      step: (s) => r.steps.push(s),
      check(what, ok, seen = undefined) {
        r.checks[what] = { ok: Boolean(ok), ...(ok || seen === undefined ? {} : { seen }) };
        return Boolean(ok);
      },
      /** A check of a step the build cannot make yet (`why`): pending, reported, not failed. */
      waiting(what, why) {
        r.pending.push(`${what} (waits for ${why})`);
      },
      five(schema, what, f) {
        if (schema !== 5) {
          r.pending.push(what);
          return null;
        }
        try {
          const [ok, seen] = f();
          return c.check(what, ok, seen);
        } catch (e) {
          return c.check(what, false, `threw: ${String(e?.message ?? e)}`);
        }
      },
      /** A picture of the scene's own (a crop it compared), kept beside its shots where the driver names a folder. */
      keep(label, png) {
        if (!env.shots) return;
        const dir = join(env.shots, name);
        mkdirSync(dir, { recursive: true });
        writeFileSync(join(dir, `crop-${label}.png`), png);
      },
      async shot(label) {
        const dir = env.shots ? join(env.shots, name) : null;
        const dpr = await p.eval("devicePixelRatio");
        const findings = await editorChecks(p, dpr).catch((e) => [
          { rule: "error", el: "", box: [], detail: String(e) },
        ]);
        r.findings.push(...findings.map((f) => ({ ...f, shot: label })));
        if (dir === null) return findings;
        mkdirSync(dir, { recursive: true });
        const { data } = await p.send("Page.captureScreenshot", { format: "png" });
        const file = join(dir, `${String(++n).padStart(2, "0")}-${label}.png`);
        writeFileSync(file, Buffer.from(data, "base64"));
        writeFileSync(`${file.slice(0, -4)}.json`, JSON.stringify({ scene: name, label, dpr, findings }, null, 1));
        r.shots.push(file);
        return findings;
      },
    };
    try {
      await body(c);
    } catch (e) {
      r.error = String(e?.stack ?? e?.message ?? e)
        .split("\n")
        .slice(0, 3)
        .join(" | ");
    }
    r.ok = r.error === undefined && Object.values(r.checks).every((x) => x.ok);
    return r;
  };
}

// ---- shared steps ----

/** Whether the checklist says the row `name` is placed (shown from its rail where a narrow window folds it). */
const isPlaced = (p, name, kind = "mouse") =>
  withRows(p, kind, () => p.eval(`!!document.querySelector(${JSON.stringify(UI.placed(name))})`));

/** The ref of the shape named `name` (`key:11`): its outline's `data-name` where the canvas gives it, else its row
 *  pressed, the selection read and let go (Escape). Null where it is not placed. */
async function refOf(p, name) {
  const named = await p.eval(
    `document.querySelector('[data-shape][data-name="${name}"]')?.getAttribute("data-shape") ?? null`,
  );
  if (named !== null || !(await isPlaced(p, name))) return named;
  await withRows(p, "mouse", () => pressOn(p, UI.placed(name)));
  const ref = await p.eval(`document.querySelector("[data-selected]")?.getAttribute("data-selected") ?? null`);
  await focusCanvas(p);
  await key(p, "Escape");
  return ref;
}

/** Escape until nothing is selected (a point, then the tool, then the shape: one level a press), five at most. */
async function letGo(p) {
  await focusCanvas(p);
  for (let i = 0; i < 5 && (await p.eval(`!!document.querySelector("[data-selected], [data-handles] [data-on]")`)); i++)
    await key(p, "Escape");
}

/** The mirror on or off as `on` asks (its button), waited for its axis where on. */
async function mirrorTo(c, on) {
  const now = await c.p.eval(
    `document.querySelector(${JSON.stringify(UI.mirror)})?.getAttribute("aria-pressed") ?? null`,
  );
  if (now === null) throw new Error("no mirror's button");
  if ((now === "true") !== on) await pressOn(c.p, UI.mirror, "", c.kind);
  if (on)
    await until(() => c.p.eval(`!!document.querySelector(${JSON.stringify(UI.axis)})`), 10000, "the mirror's axis");
}

/** The package opened with the mirror off, for a scene of one shape's gesture (the mirror's own scenes turn it on). */
async function openPlain(c, id = PKG, kind = c.kind) {
  const { asked } = await openEditor(c.p, id, { kind });
  if (asked !== null) c.step(`asked first, "Open the saved skin" answered: ${asked}`);
  await mirrorTo(c, false);
}

/** The boxes `takeOut` returned, each with its place on the picture: Place brings the spot a key is expected at into
 *  view (and a checklist shown from its rail folds as it is pressed), so the view moves after the box was read;
 *  `placeWithPen` puts each box back on the screen as the view stands (`refreshBoxes`). */
const TAKEN = new Map();

/** Selects the key `name` and deletes it (Delete on the canvas), once its row offers Place. Returns its ref and where
 *  its outline was on the screen (`{ x, y, w, h }`, updated as the view moves: `refreshBoxes`). */
async function takeOut(c, name) {
  const ref = await selectRow(c.p, name, c.kind);
  const r = JSON.parse(
    await c.p.eval(
      `JSON.stringify(document.querySelector('[data-selected="${ref}"]')?.getBoundingClientRect() ?? null)`,
    ),
  );
  const box = { x: r.x, y: r.y, w: r.width, h: r.height };
  const pbox = [
    await toPicture(c.p, { x: r.x, y: r.y }),
    await toPicture(c.p, { x: r.x + r.width, y: r.y + r.height }),
  ];
  if (!TAKEN.has(c.p)) TAKEN.set(c.p, []);
  TAKEN.get(c.p).push({ box, pbox });
  await focusCanvas(c.p);
  await key(c.p, "Delete");
  await withRows(c.p, c.kind, () =>
    until(() => c.p.eval(`!!document.querySelector(${JSON.stringify(UI.place(name))})`), 30000, `Place ${name}`),
  );
  return { ref, box };
}

/** Each box `takeOut` answered on this page put back on the screen as the view stands now. */
async function refreshBoxes(c) {
  for (const { box, pbox } of TAKEN.get(c.p) ?? []) {
    const a = await toScreen(c.p, pbox[0]);
    const b = await toScreen(c.p, pbox[1]);
    if (a === null || b === null) continue;
    Object.assign(box, { x: a.x, y: a.y, w: b.x - a.x, h: b.y - a.y });
  }
}

/** Places the row `name` by its Place: the Pen armed by it (else by its letter, reported), the hint read. */
async function placeWithPen(c, name) {
  await withRows(c.p, c.kind, () => pressOn(c.p, UI.place(name), "", c.kind));
  // the Pen armed first: a tool shows its cursor as the pointer moves over the canvas
  await until(
    async () => {
      const s = await says(c.p);
      return s.tool === "pen" || s.tool === "P";
    },
    5000,
    "the Pen armed",
  ).catch(() => false);
  if (c.kind === "mouse") {
    // then the mouse led from the pressed button into the picture in a few moves, as a hand does: to the middle of what
    // the canvas shows of the picture (a framed shape's picture runs far past the canvas's edges)
    const mid = JSON.parse(
      await c.p.eval(
        `(() => { const r = document.querySelector(${JSON.stringify(UI.picture)}).getBoundingClientRect(); const a = document.querySelector('[data-skin-canvas] [role="application"]').getBoundingClientRect(); const x0 = Math.max(r.left, a.left), x1 = Math.min(r.right, a.right), y0 = Math.max(r.top, a.top), y1 = Math.min(r.bottom, a.bottom); return JSON.stringify({ x: (x0 + x1) / 2, y: (y0 + y1) / 2 }); })()`,
      ),
    );
    const from = JSON.parse(
      await c.p.eval(
        `(() => { const r = document.querySelector(${JSON.stringify(UI.place(name))})?.getBoundingClientRect(); return JSON.stringify(r === undefined ? null : { x: r.x + r.width / 2, y: r.y + r.height / 2 }); })()`,
      ),
    ) ?? { x: mid.x - 40, y: mid.y };
    for (let i = 1; i <= 4; i++) {
      const at = { x: from.x + ((mid.x - from.x) * i) / 4, y: from.y + ((mid.y - from.y) * i) / 4 };
      await pointer(c.p, "mouse", "move", at, MOD.ctrl);
      await sleep(30);
    }
    await sleep(150);
  }
  await refreshBoxes(c);
  const s = await says(c.p);
  c.check(`Place ${name} arms the Pen`, s.tool === "pen" || s.tool === "P", s.tool);
  if (!(s.tool === "pen" || s.tool === "P")) await arm(c.p, "P", c.kind);
  return s;
}

/** Points inside a box (`{ x, y, w, h }`, screen), each a fraction of its width and height across. */
const inBox = (box, fractions) => fractions.map(([fx, fy]) => ({ x: box.x + box.w * fx, y: box.y + box.h * fy }));

/** Draws a polygon by clicks at `at` (screen), Ctrl held (no snapping), closed by a click on the first point, the hint
 *  read after each click and over the first point. Returns the picture points the clicks were at (read before each
 *  click), the words seen, and the outline's last preview before the close. */
async function drawPolygon(c, at, { close = "first" } = {}) {
  const pts = [];
  const seen = [];
  const marks = [];
  for (const q of at) {
    pts.push(await toPicture(c.p, q));
    await click(c.p, q, { kind: c.kind, mods: MOD.ctrl });
    // the pointer led on a little: the rubber band runs from the point to it
    if (c.kind === "mouse") {
      await pointer(c.p, "mouse", "move", { x: q.x + 12, y: q.y + 9 }, MOD.ctrl);
      await sleep(80);
    }
    seen.push(await says(c.p));
    marks.push(await marksOf(c.p, "drawing"));
  }
  let over = null;
  if (c.kind === "mouse") {
    await pointer(c.p, "mouse", "move", at[0], MOD.ctrl);
    await sleep(120);
    over = await says(c.p);
  }
  const last = await c.p.eval(`document.querySelector(${JSON.stringify(UI.drawing)})?.getAttribute("d") ?? null`);
  if (close === "first") await click(c.p, at[0], { kind: c.kind, mods: MOD.ctrl });
  else {
    await focusCanvas(c.p);
    await key(c.p, "Enter");
  }
  await sleep(200);
  return { pts, seen, marks, over, last };
}

/** Saves the package as a copy and exports it from Skins: its view (`side`, `pose`), the schema, the manifest, the
 *  copy's id; with `reopen`, the editor reopened on the copy. */
async function savedView(c, where = {}, reopen = false) {
  // the mirror as it was: a package opens with it on, and the reopened canvas is compared with the saved one
  const mirrorWas = await c.p.eval(
    `document.querySelector(${JSON.stringify(UI.mirror)})?.getAttribute("aria-pressed")`,
  );
  const id = await saveCopy(c.p, c.kind);
  c.step(`saved as ${id}`);
  await backToSkins(c.p, id, c.kind);
  const e = await exported(c.host, id, where);
  if (reopen) {
    await openEditor(c.p, id, { kind: c.kind });
    if (mirrorWas === "true" || mirrorWas === "false") await mirrorTo(c, mirrorWas === "true");
  }
  return { ...e, id };
}

/** The ring (or, on an older file, the path) of the outline `name` of a view. */
const outlineIn = (view, name, kind = "key") => outlinesOf(view).find((o) => o.kind === kind && o.name === name);

/** The no-jump check: the outline as drawn in its last frame before the release against the outline
 *  committed (`after`), on the screen. */
async function noJump(c, what, rec, after) {
  const before = rec.d.findLast((d) => d !== null && d !== undefined) ?? null;
  if (before === null || after === null) return c.check(`${what}: no jump on release`, false, "no outline drawn");
  const g = await pathGap(c.p, before, after);
  return c.check(`${what}: no jump on release`, g.screen <= JUMP_PX, `${g.screen.toFixed(3)} screen px`);
}

/** The still view: nothing panned or zoomed while the frames were recorded. */
function stillView(c, what, rec) {
  const moved = viewMoved(rec);
  return c.check(`${what}: the view stays still`, moved.length === 0, moved.slice(0, 3));
}

/** A gesture's undo step as the editor names it. */
async function stepNamed(c, what, words) {
  const said = await undoStep(c.p);
  return c.check(`${what}: one undo step, "${words}"`, said?.toLowerCase() === words.toLowerCase(), said);
}

/** The point mark of shape `ref` nearest the picture's point `at`. */
async function pointNear(c, ref, at, role = "point") {
  const s = await toScreen(c.p, at);
  const marks = (await marksOf(c.p, ref)).filter((m) => m.role === role);
  if (marks.length === 0) throw new Error(`${ref} shows no ${role} mark`);
  return marks.reduce((a, b) => (Math.hypot(a.x - s.x, a.y - s.y) <= Math.hypot(b.x - s.x, b.y - s.y) ? a : b));
}

/** The middle of the side from point `a` to point `b` of a ring as drawn (picture pixels), and its outward normal. */
function sideMiddle(ring, i) {
  const [A, B] = [pointOf(ring[i]).at, pointOf(ring[(i + 1) % ring.length]).at];
  const mid = [(A[0] + B[0]) / 2, (A[1] + B[1]) / 2];
  const l = gap(A, B);
  return { mid, normal: [(B[1] - A[1]) / l, -(B[0] - A[0]) / l] };
}

// ---- the scenes ----

const penPolygon = scene("skin-editor-pen-polygon", async (c) => {
  await openPlain(c);
  const { ref, box } = await takeOut(c, "1");
  c.step(`key 1 (${ref}) taken out`);
  const armed = await placeWithPen(c, "1");
  c.check("the Pen's hint as Place arms it", armed.hint?.includes(SAY.pen), armed.hint);
  c.check("the Pen's crosshair", armed.cursor === "crosshair", armed.cursor);
  await c.shot("pen-armed");
  const at = inBox(box, [
    [0.25, 0.25],
    [0.75, 0.25],
    [0.75, 0.75],
    [0.25, 0.75],
  ]);
  const rec = await frames(c.p, [UI.drawing, UI.selectedOf(ref)]);
  const drawn = await drawPolygon(c, at);
  const after = await says(c.p);
  const fr = await rec.stop();
  c.check("the rubber band from the first point", drawn.seen[0].rubberBand, drawn.seen[0].rubberBand);
  if (drawn.over !== null) {
    c.check("the close ring over the first point", drawn.over.closeRing, drawn.over.closeRing);
    c.check("the close hint over the first point", drawn.over.hint?.includes(SAY.close), drawn.over.hint);
  }
  c.check(
    "no handle drawn while drawing",
    (await marksOf(c.p, "drawing")).every((m) => m.role !== "tip"),
    "a handle's tip",
  );
  // a key drawn back is a new entry of its view: the outline just closed is the only selection
  c.check("the outline closed and selected", after.selected.length === 1 && after.selected[0] !== ref, [
    ref,
    after.selected,
  ]);
  c.check("the hint names key 1 placed and the chain's next", SAY.placed.test(after.hint ?? ""), after.hint);
  c.check("Unsaved changes", after.unsaved, after.unsaved);
  stillView(c, "drawing", fr);
  c.check(
    "a square for each click",
    drawn.marks
      .slice(0, 3)
      .every((m, i) => m.filter((x) => x.role === "point").length === i + 1 && m.every((x) => x.kind === "corner")),
    drawn.marks,
  );
  await stepNamed(c, "the outline", "draw key 1");
  await c.shot("pen-closed");
  const { view, schema } = await savedView(c);
  const one = outlineIn(view, "1");
  const want = `M ${drawn.pts.map((q) => `${String(h2(q[0]))} ${String(h2(q[1]))}`).join(" L ")} Z`;
  const g = one?.d ? await pathGap(c.p, one.d, want) : null;
  c.check("key 1 drawn where the clicks were", g !== null && g.px <= FILE_PX, g);
  c.five(schema, "key 1 four corners [x, y] at the clicks", () => [
    one.ring.length === 4 &&
      one.ring.every((q, i) => Array.isArray(q) && q.length === 2 && gap(q, drawn.pts[i]) <= FILE_PX),
    one.ring,
  ]);
});

const penSmooth = scene("skin-editor-pen-smooth", async (c) => {
  await openPlain(c);
  const { box } = await takeOut(c, "1");
  await placeWithPen(c, "1");
  // a click, a press-drag, a click, a press-drag, a click, then Enter
  const at = inBox(box, [
    [0.2, 0.3],
    [0.5, 0.15],
    [0.8, 0.3],
    [0.8, 0.75],
    [0.2, 0.75],
  ]);
  const pts = [];
  const releases = [];
  for (const [i, q] of at.entries()) {
    if (i === 1 || i === 3) {
      const to = { x: q.x + 12, y: q.y };
      const rec = await frames(c.p, [UI.drawing]);
      await drag(c.p, q, to, { kind: c.kind, mods: MOD.ctrl, hold: true });
      const mid = await says(c.p);
      // the point under the pointer, the drawing's last (a point dragged before is smooth already)
      const pen = (await marksOf(c.p, "drawing")).filter((m) => m.role !== "tip");
      c.check(
        `press-drag ${String(i)}: a circle follows the pointer`,
        pen.at(-1)?.kind === "smooth",
        pen.map((m) => m.kind),
      );
      if (i === 1) await c.shot("pen-press-drag");
      await release(c.p, to, { kind: c.kind, mods: MOD.ctrl });
      const fr = await rec.stop();
      await noJump(c, `press-drag ${String(i)}`, fr, mid.drawing);
      pts.push(await toPicture(c.p, to));
      releases.push(i);
    } else {
      pts.push(await toPicture(c.p, q));
      await click(c.p, q, { kind: c.kind, mods: MOD.ctrl });
    }
  }
  await focusCanvas(c.p);
  await key(c.p, "Enter");
  await sleep(200);
  await c.shot("pen-smooth-closed");
  const { view, schema } = await savedView(c);
  const one = outlineIn(view, "1");
  c.five(schema, "the dragged points smooth, with the smooth rule's handles", () => {
    const ring = one.ring.map(pointOf);
    const bad = releases.filter((i) => {
      const q = ring[i];
      const want = smoothHandles(ring[(i + 4) % 5].at, q.at, ring[(i + 1) % 5].at);
      return !(q.smooth && q.in && q.out && gap(q.in, want.in) <= FILE_PX && gap(q.out, want.out) <= FILE_PX);
    });
    return [ring.length === 5 && bad.length === 0, one.ring];
  });
  c.five(schema, "the clicked points corners", () => [
    [0, 2, 4].every((i) => pointOf(one.ring[i]).kind === "corner"),
    [0, 2, 4].map((i) => one.ring[i]),
  ]);
  c.five(schema, "the dragged points where let go", () => [
    releases.every((i) => gap(pointOf(one.ring[i]).at, pts[i]) <= FILE_PX),
    releases.map((i) => [one.ring[i], pts[i]]),
  ]);
});

const penToggle = scene("skin-editor-pen-toggle", async (c) => {
  await openPlain(c);
  const { box } = await takeOut(c, "1");
  await placeWithPen(c, "1");
  const at = inBox(box, [
    [0.25, 0.25],
    [0.75, 0.25],
    [0.75, 0.75],
    [0.25, 0.75],
  ]);
  for (const q of at) await click(c.p, q, { kind: c.kind, mods: MOD.ctrl });
  // while drawing: point 1 (a corner) double-clicked, a smooth point now, and no point added
  await doubleClick(c.p, at[1], { kind: c.kind, mods: MOD.ctrl });
  const drawing = await marksOf(c.p, "drawing");
  c.check(
    "while drawing: a double-click makes point 1 a circle",
    drawing.find((m) => m.i === 1)?.kind === "smooth",
    drawing,
  );
  c.check(
    "while drawing: a double-click adds no point",
    drawing.filter((m) => m.role === "point").length === 4,
    drawing.length,
  );
  await click(c.p, at[0], { kind: c.kind, mods: MOD.ctrl });
  // closed: Points, point 3 double-clicked (the key drawn back is a new entry: its ref read again)
  const ref = (await says(c.p)).selected[0] ?? (await refOf(c.p, "1"));
  if (ref === null) throw new Error("key 1 not placed by the close");
  await arm(c.p, "A", c.kind);
  const p3 = await pointNear(c, ref, await toPicture(c.p, at[3]));
  await doubleClick(c.p, p3, { kind: c.kind });
  const marks = await marksOf(c.p, ref);
  const p3after = marks.find((m) => m.role === "point" && m.i === 3);
  c.check("with Points: a double-click makes point 3 a circle", p3after?.kind === "smooth", p3after);
  await c.shot("toggled");
  const { view, schema } = await savedView(c);
  const one = outlineIn(view, "1");
  c.five(schema, "points 1 and 3 smooth, 0 and 2 corners", () => [
    one.ring.map((q) => pointOf(q).kind).join(" ") === "corner smooth corner smooth",
    one.ring,
  ]);
});

/** The grey front's left soft key before an edit. Read the built-in package served beside the page, independently
 *  of the editor's document and the copy it exports. The gestures use its four rounded corners, top right first. */
async function softKeyCorners(c) {
  const { view } = await exportedBuiltIn(c, { look: "grey" });
  const ring = outlineIn(view, "lsk").ring;
  if (ring?.length !== 4 || !ring.every((p) => pointOf(p).kind === "rounded")) {
    throw new Error("the grey front's left soft key needs four rounded corners");
  }
  return ring;
}

const pointDrag = scene("skin-editor-point-drag", async (c) => {
  await openPlain(c);
  const corners = await softKeyCorners(c);
  const ref = await selectRow(c.p, "lsk", c.kind);
  await arm(c.p, "A", c.kind);
  const near = await pointNear(c, ref, corners[0]);
  const m = await markAt(c.p, ref, near.id);
  // its hint before the press
  await pointer(c.p, "mouse", "move", m, MOD.ctrl);
  await sleep(150);
  const before = await says(c.p);
  if (c.kind === "mouse") c.check("the point's hint", SAY.point.test(before.hint ?? ""), before.hint);
  await c.shot("point-hover");
  const scale = before.scale ?? 1;
  const rec = await frames(c.p, [UI.selectedOf(ref), UI.shape(ref)]);
  const to = { x: m.x + 8, y: m.y };
  await drag(c.p, m, to, { kind: c.kind, mods: MOD.ctrl, hold: true });
  await c.shot("point-mid-drag");
  await release(c.p, to, { kind: c.kind, mods: MOD.ctrl });
  const fr = await rec.stop();
  const after = await says(c.p);
  await noJump(c, "the point's drag", fr, await drawnD(c.p, ref));
  stillView(c, "the point's drag", fr);
  c.check("the shape still selected", after.selected.includes(ref), after.selected);
  c.check(
    "the point still selected",
    after.on.some((o) => o.startsWith(`${ref} `)),
    after.on,
  );
  await stepNamed(c, "the point's drag", "move a point of key lsk");
  const { view, schema } = await savedView(c);
  const lsk = outlineIn(view, "lsk");
  c.five(schema, "lsk's top right point moved 8 screen px right", () => {
    const q = pointOf(lsk.ring[0]).at;
    return [Math.abs(q[0] - (corners[0][0] + 8 / scale)) <= 0.02 && Math.abs(q[1] - corners[0][1]) <= 0.01, [q, scale]];
  });
  c.five(schema, "lsk's four radii kept", () => [
    lsk.ring.every((q, i) => pointOf(q).r === corners[i][2]),
    lsk.ring.map((q) => pointOf(q).r),
  ]);
  c.five(schema, "lsk's other points where they were", () => [
    [1, 2, 3].every((i) => gap(pointOf(lsk.ring[i]).at, corners[i]) === 0),
    lsk.ring,
  ]);
});

const handleDrag = scene("skin-editor-handle-drag", async (c) => {
  await openPlain(c);
  const ref = await selectRow(c.p, "up", c.kind);
  await arm(c.p, "A", c.kind);
  const was = outlineIn((await exportedBuiltIn(c)).view, "up");
  // point 1 of up: a smooth point; selected, its handles shown
  const p1 = pointOf(was.ring?.[1] ?? { at: [249.43, 496.05], in: [-2.31, 0.99], out: [5.12, -2.2] });
  const mark = await pointNear(c, ref, p1.at);
  await click(c.p, mark, { kind: c.kind });
  const tipAt = [p1.at[0] + (p1.out?.[0] ?? 0), p1.at[1] + (p1.out?.[1] ?? 0)];
  const tip = await pointNear(c, ref, tipAt, "tip");
  const rec = await frames(c.p, [UI.selectedOf(ref), UI.shape(ref)]);
  const to = { x: tip.x, y: tip.y - 6 };
  await drag(c.p, tip, to, { kind: c.kind, mods: MOD.ctrl, hold: true });
  await c.shot("handle-mid-drag");
  await release(c.p, to, { kind: c.kind, mods: MOD.ctrl });
  const fr = await rec.stop();
  const changes = new Set(fr.d.filter((d) => d !== null)).size;
  c.check("the side redrawn live while the handle moves", changes >= 3, changes);
  await noJump(c, "the handle's drag", fr, await drawnD(c.p, ref));
  await stepNamed(c, "the handle's drag", "move a handle of key up");
  const { view, schema } = await savedView(c);
  const up = outlineIn(view, "up");
  c.five(schema, "point 1 still smooth: its handles in line within 0.5°", () => {
    const k = kinkDeg(up.ring[1]);
    return [pointOf(up.ring[1]).smooth && k !== null && k <= 0.5, k];
  });
  c.five(schema, "point 1's in-handle as long as it was", () => {
    const q = pointOf(up.ring[1]);
    return [
      q.in !== null && p1.in !== null && Math.abs(Math.hypot(...q.in) - Math.hypot(...p1.in)) <= FILE_PX,
      [q.in, p1.in],
    ];
  });
});

/** The built-in package's own view as the page serves it (the grey front), read alike. */
const exportedBuiltIn = async (c, where = {}) => viewOf(await builtIn(c.p, PKG), where);

const sideBend = scene("skin-editor-side-bend", async (c) => {
  await openPlain(c);
  const { ref, box } = await takeOut(c, "1");
  await placeWithPen(c, "1");
  const at = inBox(box, [
    [0.2, 0.2],
    [0.8, 0.2],
    [0.8, 0.8],
    [0.2, 0.8],
  ]);
  const drawn = await drawPolygon(c, at);
  await arm(c.p, "A", c.kind);
  // the top side's middle, hovered: the side ringed and its hint, the bend cursor
  const ring = drawn.pts.map((q) => [h2(q[0]), h2(q[1])]);
  const { mid } = sideMiddle(ring, 0);
  const m = await toScreen(c.p, mid);
  await pointer(c.p, "mouse", "move", m, MOD.ctrl);
  await sleep(150);
  const hover = await says(c.p);
  if (c.kind === "mouse") {
    c.check("the side's hint", hover.hint?.includes(SAY.side), hover.hint);
    c.check("a bend cursor over the side", hover.cursor !== "default" && hover.cursor !== "auto", hover.cursor);
  }
  const rec = await frames(c.p, [UI.selectedOf(ref), UI.shape(ref)]);
  const to = { x: m.x, y: m.y - 6 };
  await drag(c.p, m, to, { kind: c.kind, mods: MOD.ctrl, hold: true });
  await c.shot("side-mid-bend");
  await release(c.p, to, { kind: c.kind, mods: MOD.ctrl });
  const fr = await rec.stop();
  await noJump(c, "the bend", fr, await drawnD(c.p, ref));
  await stepNamed(c, "the bend", "bend a side of key 1");
  const under = await toPicture(c.p, to);
  const { view, schema } = await savedView(c);
  const one = outlineIn(view, "1");
  c.five(schema, "the top side a cubic", () => [
    pointOf(one.ring[0]).out !== null || pointOf(one.ring[1]).in !== null,
    one.ring,
  ]);
  c.five(schema, "its points where they were", () => [
    one.ring.every((q, i) => gap(pointOf(q).at, ring[i]) <= FILE_PX),
    one.ring,
  ]);
  const g = one?.d ? await nearestOn(c.p, one.d, under) : null;
  c.check("the bent side under the pointer at release (0.5 screen px)", g !== null && g.screen <= JUMP_PX, g);
});

const sideBesideRound = scene("skin-editor-side-beside-round", async (c) => {
  await openPlain(c);
  const corners = await softKeyCorners(c);
  const ref = await selectRow(c.p, "lsk", c.kind);
  await arm(c.p, "A", c.kind);
  const { mid } = sideMiddle(corners, 3);
  const m = await toScreen(c.p, mid);
  const radiiBefore = (await marksOf(c.p, ref)).filter((x) => x.role === "radius").length;
  await drag(c.p, m, { x: m.x, y: m.y - 4 }, { kind: c.kind, mods: MOD.ctrl });
  const after = await says(c.p);
  const radiiAfter = (await marksOf(c.p, ref)).filter((x) => x.role === "radius").length;
  c.check(
    "the two top corners' radius dots gone",
    radiiBefore - radiiAfter === 2 || (radiiBefore === 0 && radiiAfter === 0),
    [radiiBefore, radiiAfter],
  );
  c.check(
    "the hint says the corners were written as points",
    /round|radius|corner/i.test(`${after.hint} ${after.said}`),
    `${after.hint} | ${after.said}`,
  );
  await c.shot("side-beside-round");
  const { view, schema } = await savedView(c);
  const lsk = outlineIn(view, "lsk");
  c.five(schema, "lsk's top corners written as their tangent points", () => {
    const want = [
      ...tangentPoints(corners[3], corners[0], corners[1], corners[0][2]),
      ...tangentPoints(corners[2], corners[3], corners[0], corners[3][2]),
    ].map((q) => q.at);
    const got = lsk.ring.map((q) => pointOf(q).at);
    return [lsk.ring.length === 6 && want.every((w) => got.some((g) => gap(g, w) <= FILE_PX)), lsk.ring];
  });
  c.five(schema, "lsk's bottom corners as they were", () => [
    [corners[1], corners[2]].every((w) => lsk.ring.some((q) => gap(pointOf(q).at, w) === 0 && pointOf(q).r === w[2])),
    lsk.ring,
  ]);
});

const radius = scene("skin-editor-radius", async (c) => {
  await openPlain(c);
  const corners = await softKeyCorners(c);
  const ref = await selectRow(c.p, "lsk", c.kind);
  await arm(c.p, "A", c.kind);
  const corner = await pointNear(c, ref, corners[0]);
  await click(c.p, corner, { kind: c.kind });
  const dot = await pointNear(c, ref, corners[0], "radius");
  await pointer(c.p, "mouse", "move", dot, MOD.ctrl);
  await sleep(150);
  const hover = await says(c.p);
  if (c.kind === "mouse") c.check("the radius dot's hint", hover.hint?.includes(SAY.radius), hover.hint);
  c.check(
    "the dot 20 px or more from its corner's mark",
    Math.hypot(dot.x - corner.x, dot.y - corner.y) >= 20 - 0.05,
    Math.hypot(dot.x - corner.x, dot.y - corner.y),
  );
  // dragged in a little: the readout while it moves, r as shown once let go
  const inward = { x: dot.x + (corner.x - dot.x) * 0.3, y: dot.y + (corner.y - dot.y) * 0.3 };
  await drag(c.p, dot, inward, { kind: c.kind, mods: MOD.ctrl, hold: true });
  const mid = await says(c.p);
  c.check("the radius's readout while dragged", /^\d+(\.\d+)? px$/.test(mid.readout ?? ""), mid.readout);
  await c.shot("radius-mid-drag");
  await release(c.p, inward, { kind: c.kind, mods: MOD.ctrl });
  await stepNamed(c, "the radius's drag", "round a corner of key lsk");
  const field = () => c.p.eval(`document.querySelector(${JSON.stringify(UI.field("r"))})?.value ?? null`);
  const shown = parseFloat(mid.readout ?? "NaN");
  const r1 = Number(await field());
  c.check("r as dragged, rounded toward zero", Number.isFinite(r1) && r1 <= shown + 0.005 && r1 >= shown - 0.06, [
    r1,
    shown,
  ]);
  // out past the cap: the dot stops, the hint says why
  const d2 = await pointNear(c, ref, corners[0], "radius");
  // along the bisector, as far as the shape's box goes and as far again: past what the sides allow at any zoom
  const sb = JSON.parse(
    await c.p.eval(`JSON.stringify(document.querySelector('[data-shape="${ref}"]')?.getBoundingClientRect() ?? null)`),
  );
  const reach = sb === null ? 200 : Math.hypot(sb.width, sb.height) * 2;
  const len = Math.hypot(d2.x - corner.x, d2.y - corner.y) || 1;
  const far = { x: d2.x + ((d2.x - corner.x) / len) * reach, y: d2.y + ((d2.y - corner.y) / len) * reach };
  await drag(c.p, d2, far, { kind: c.kind, mods: MOD.ctrl, hold: true });
  const capped = await says(c.p);
  c.check("at the cap the hint says so", capped.hint?.includes(SAY.cap), capped.hint);
  await release(c.p, far, { kind: c.kind, mods: MOD.ctrl });
  await key(c.p, "z", MOD.ctrl);
  // onto the corner: sharp
  const d3 = await pointNear(c, ref, corners[0], "radius");
  await drag(c.p, d3, corner, { kind: c.kind, mods: MOD.ctrl, steps: 12 });
  c.check("dragged to 0: no radius", Number((await field()) ?? "0") === 0, await field());
  // `]`: half a pixel
  await focusCanvas(c.p);
  await key(c.p, "]");
  const { view, schema } = await savedView(c);
  const lsk = outlineIn(view, "lsk");
  c.five(schema, "after `]` on a sharp corner: r 0.5", () => [
    Array.isArray(lsk.ring[0]) && lsk.ring[0].length === 3 && lsk.ring[0][2] === 0.5,
    lsk.ring[0],
  ]);
});

const deletePoint = scene("skin-editor-delete", async (c) => {
  await openPlain(c);
  const was = outlineIn((await exportedBuiltIn(c)).view, "5");
  const ref = await selectRow(c.p, "5", c.kind);
  await arm(c.p, "A", c.kind);
  const marks = (await marksOf(c.p, ref)).filter((m) => m.role === "point");
  const first = marks[0];
  await click(c.p, first, { kind: c.kind });
  await focusCanvas(c.p);
  await key(c.p, "Delete");
  await sleep(200);
  await c.shot("point-deleted");
  const left = (await marksOf(c.p, ref)).filter((m) => m.role === "point").length;
  c.check("the point gone", left === marks.length - 1, [marks.length, left]);
  const took = await undoStep(c.p);
  c.check(
    'the point\'s deletion one undo step, "delete point N of key 5"',
    /^delete point \d+ of key 5$/i.test(took ?? ""),
    took,
  );
  // the key itself: Select, Delete; its row offers Place
  await arm(c.p, "V", c.kind);
  await selectRow(c.p, "5", c.kind);
  await focusCanvas(c.p);
  await key(c.p, "Delete");
  const placeShown = await until(
    () => c.p.eval(`!!document.querySelector(${JSON.stringify(UI.place("5"))})`),
    10000,
    "Place 5",
  ).catch(() => false);
  c.check("key 5's row offers Place", placeShown, placeShown);
  await stepNamed(c, "the key's deletion", "delete key 5");
  const s = await says(c.p);
  c.check("the hint offers Undo", /undo/i.test(`${s.hint} ${s.said}`), `${s.hint} | ${s.said}`);
  await c.shot("key-taken-out");
  // undone once: the key back with its point out (saved and read); then again: the point back
  await key(c.p, "z", MOD.ctrl);
  const back5 = await until(() => isPlaced(c.p, "5"), 5000, "key 5 placed again").catch(() => false);
  c.check("undo brings key 5 back", back5, back5);
  const { view, schema } = await savedView(c, {}, true);
  const five = outlineIn(view, "5");
  c.five(schema, "key 5 one point fewer, its neighbours' handles kept", () => {
    const ring = was.ring;
    const n = ring.length;
    const i = first.i ?? 0;
    const [before, after] = [pointOf(ring[(i - 1 + n) % n]), pointOf(ring[(i + 1) % n])];
    const now = five.ring.map(pointOf);
    const b = now.find((q) => gap(q.at, before.at) === 0);
    const a = now.find((q) => gap(q.at, after.at) === 0);
    const same = (x, y) => (x === null && y === null) || (x !== null && y !== null && gap(x, y) === 0);
    return [
      five.ring.length === n - 1 &&
        b !== undefined &&
        a !== undefined &&
        same(b.out, before.out) &&
        same(a.in, after.in),
      five.ring,
    ];
  });
});

const mirrorMode = scene("skin-editor-mirror-mode", async (c) => {
  await openEditor(c.p, PKG, { kind: c.kind });
  await mirrorTo(c, true);
  const four = await selectRow(c.p, "4", c.kind);
  await arm(c.p, "A", c.kind);
  const pts = (await marksOf(c.p, four)).filter((m) => m.role === "point");
  const steps = [];
  // a point dragged: the partner's ghost while it moves
  await drag(c.p, pts[0], { x: pts[0].x + 6, y: pts[0].y }, { kind: c.kind, mods: MOD.ctrl, hold: true });
  const mid = await says(c.p);
  c.check("a ghost of key 6 while the point moves", mid.ghosts > 0, mid.ghosts);
  await c.shot("mirror-mid-drag");
  await release(c.p, { x: pts[0].x + 6, y: pts[0].y }, { kind: c.kind, mods: MOD.ctrl });
  steps.push(await undoStep(c.p));
  // a radius dot
  await click(c.p, (await marksOf(c.p, four)).filter((m) => m.role === "point")[1], { kind: c.kind });
  const dot = (await marksOf(c.p, four)).find((m) => m.role === "radius");
  if (dot !== undefined) {
    await drag(c.p, dot, { x: dot.x + 2, y: dot.y + 2 }, { kind: c.kind, mods: MOD.ctrl });
    steps.push(await undoStep(c.p));
  }
  // a side bent (its middle between points 2 and 3), then a handle of it
  const [a, b] = (await marksOf(c.p, four)).filter((m) => m.role === "point").slice(2, 4);
  if (a !== undefined && b !== undefined) {
    const m = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
    await drag(c.p, m, { x: m.x, y: m.y + 4 }, { kind: c.kind, mods: MOD.ctrl });
    steps.push(await undoStep(c.p));
    const tip = (await marksOf(c.p, four)).find((x) => x.role === "tip");
    if (tip !== undefined) {
      await drag(c.p, tip, { x: tip.x + 3, y: tip.y }, { kind: c.kind, mods: MOD.ctrl });
      steps.push(await undoStep(c.p));
    }
  }
  // a nudge
  await focusCanvas(c.p);
  await key(c.p, "ArrowRight");
  steps.push(await undoStep(c.p));
  c.check(
    "each gesture one undo step naming both keys",
    steps.every((s) => s !== null && /\b4 and 6\b/i.test(s)),
    steps,
  );
  const { id } = await savedView(c, {}, true);
  await selectRow(c.p, "4", c.kind);
  const off = await until(
    () =>
      c.p.eval(
        `document.querySelector("[data-mirror-panel] [data-mirror-off], [data-mirror-off]")?.getAttribute("data-mirror-off") ?? null`,
      ),
    30000,
    "the pair's gap in the page's frame",
  ).catch(() => null);
  c.check(
    `${id}: key 6 key 4's mirror image within ${String(MIRROR_PX)} px in the page's frame`,
    off !== null && Number(off) <= MIRROR_PX,
    off,
  );
});

const mirrorDelete = scene("skin-editor-mirror-delete", async (c) => {
  await openEditor(c.p, PKG, { kind: c.kind });
  await mirrorTo(c, true);
  await selectRow(c.p, "4", c.kind);
  await focusCanvas(c.p);
  await key(c.p, "Delete");
  const both = await until(
    async () =>
      (await c.p.eval(
        `!!document.querySelector(${JSON.stringify(UI.place("4"))}) && !!document.querySelector(${JSON.stringify(UI.place("6"))})`,
      )) || null,
    10000,
    "Place on 4 and 6",
  ).catch(() => false);
  c.check("both rows show Place", both, both);
  await c.shot("pair-taken-out");
  const { view } = await savedView(c);
  c.check(
    "keys 4 and 6 gone from the file",
    !outlineIn(view, "4") && !outlineIn(view, "6"),
    outlinesOf(view).map((o) => o.name),
  );
  // the built-in opened again: delete and undo once, both back
  await openEditor(c.p, PKG, { kind: c.kind });
  await mirrorTo(c, true);
  await selectRow(c.p, "4", c.kind);
  await focusCanvas(c.p);
  await key(c.p, "Delete");
  await key(c.p, "z", MOD.ctrl);
  c.check("one undo brings both back", (await isPlaced(c.p, "4")) && (await isPlaced(c.p, "6")), [
    await isPlaced(c.p, "4"),
    await isPlaced(c.p, "6"),
  ]);
});

/** The editor's document as its canonical text, where the page gives it (`window.__ngfxe.skinEditor.text()`), else
 *  null. */
const docText = (p) => p.eval("window.__ngfxe?.skinEditor?.text?.() ?? null");

const undoAll = scene("skin-editor-undo-all", async (c) => {
  await openPlain(c);
  const corners = await softKeyCorners(c);
  await key(c.p, "0");
  const opened = await docText(c.p);
  const cropA = await canvasCrop(c.p);
  // five gestures: a point dragged, a radius set, a side bent, a point deleted, a nudge
  let n = 0;
  const lsk = await selectRow(c.p, "lsk", c.kind);
  await arm(c.p, "A", c.kind);
  const p0 = await pointNear(c, lsk, corners[0]);
  await drag(c.p, p0, { x: p0.x + 5, y: p0.y }, { kind: c.kind, mods: MOD.ctrl });
  n++;
  await focusCanvas(c.p);
  await key(c.p, "]");
  n++;
  const two = await selectRow(c.p, "2", c.kind);
  const pts = (await marksOf(c.p, two)).filter((m) => m.role === "point");
  const m = { x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2 };
  await drag(c.p, m, { x: m.x, y: m.y - 4 }, { kind: c.kind, mods: MOD.ctrl });
  n++;
  await click(c.p, (await marksOf(c.p, two)).filter((x) => x.role === "point")[0], { kind: c.kind });
  await focusCanvas(c.p);
  await key(c.p, "Delete");
  n++;
  await key(c.p, "ArrowDown");
  n++;
  await letGo(c.p);
  await key(c.p, "0");
  const edited = await docText(c.p);
  const cropB = await canvasCrop(c.p);
  for (let i = 0; i < n; i++) await key(c.p, "z", MOD.ctrl);
  c.check("nothing left to undo", (await undoStep(c.p)) === null, await undoStep(c.p));
  // undo restores the selection; let go before comparing the canvas with the one as opened
  await letGo(c.p);
  await key(c.p, "0");
  const back = await docText(c.p);
  const cropA2 = await canvasCrop(c.p);
  const a = pixelsApart(cropA, cropA2);
  if (a.count > CROP_PIXELS) {
    c.keep("opened", cropA);
    c.keep("undone", cropA2);
  }
  // where they differ, what the canvas draws over the document then: a ring, a preview, a mark left on
  const over =
    a.count <= CROP_PIXELS
      ? null
      : await c.p.eval(
          `JSON.stringify([...document.querySelectorAll("[data-skin-canvas] [data-preview], [data-skin-canvas] [data-on], [data-skin-canvas] [data-selected]")].map((e) => [...e.attributes].filter((x) => x.name.startsWith("data-")).map((x) => x.name + (x.value === "" ? "" : "=" + x.value)).join(" ")))`,
        );
  c.check("the canvas as opened after undoing all", a.count <= CROP_PIXELS, { ...a, over: JSON.parse(over ?? "null") });
  if (opened !== null) c.check("the document's bytes as opened", back === opened, "differ");
  for (let i = 0; i < n; i++) await key(c.p, "z", MOD.ctrl | MOD.shift);
  await letGo(c.p);
  await key(c.p, "0");
  const again = await docText(c.p);
  const cropB2 = await canvasCrop(c.p);
  const b = pixelsApart(cropB, cropB2);
  if (b.count > CROP_PIXELS) {
    c.keep("edited", cropB);
    c.keep("redone", cropB2);
  }
  c.check("the canvas as edited after redoing all", b.count <= CROP_PIXELS, b);
  if (edited !== null) c.check("the document's bytes as edited", again === edited, "differ");
  else c.step("the page gives no document text: the bytes compared through the screen alone");
});

const select = scene("skin-editor-select", async (c) => {
  await openPlain(c);
  await arm(c.p, "V", c.kind);
  await key(c.p, "Escape");
  const refs = {};
  for (const k of ["1", "2", "3", "4"]) refs[k] = await refOf(c.p, k);
  const boxOf = (ref) =>
    c.p.eval(
      `(() => { const r = document.querySelector('[data-shape="${ref}"]')?.getBoundingClientRect(); return r ? [r.x, r.y, r.width, r.height] : null; })()`,
    );
  const bs = await Promise.all(["1", "2", "3"].map((k) => boxOf(refs[k])));
  const u = [
    Math.min(...bs.map((b) => b[0])),
    Math.min(...bs.map((b) => b[1])),
    Math.max(...bs.map((b) => b[0] + b[2])),
    Math.max(...bs.map((b) => b[1] + b[3])),
  ];
  // a spot of the canvas's own (no panel over it) that takes no shape: a marquee's start
  const clear = async (q) => {
    await pointer(c.p, "mouse", "move", q);
    await sleep(80);
    const own = await c.p.eval(
      `document.querySelector(${JSON.stringify(UI.canvas)})?.contains(document.elementFromPoint(${String(q.x)}, ${String(q.y)})) ?? false`,
    );
    return own && !(await c.p.eval(`!!document.querySelector('[data-preview="hover"]')`));
  };
  /** A marquee round the box `[x0, y0, x1, y1]` from the first of its corners `d` px out whose start is clear, to the
   *  opposite corner as far out: `{ from, to }`, or null. */
  const roundBox = async ([x0, y0, x1, y1]) => {
    for (const d of [3, 5, 8, 12])
      for (const [sx, sy] of [
        [-1, -1],
        [1, -1],
        [-1, 1],
        [1, 1],
      ]) {
        const q = { x: sx < 0 ? x0 - d : x1 + d, y: sy < 0 ? y0 - d : y1 + d };
        if (await clear(q)) return { from: q, to: { x: sx < 0 ? x1 + d : x0 - d, y: sy < 0 ? y1 + d : y0 - d } };
      }
    return null;
  };
  // a marquee from nothing round keys 1-3
  const round13 = await roundBox(u);
  if (round13 === null) throw new Error("no start for a marquee clear of every shape round keys 1-3");
  const { from, to } = round13;
  await drag(c.p, from, to, { kind: c.kind, hold: true });
  c.check(
    "the marquee drawn while it runs",
    await c.p.eval(`!!document.querySelector(${JSON.stringify(UI.marquee)})`),
    false,
  );
  await c.shot("marquee");
  await release(c.p, to, { kind: c.kind });
  const sel = async () => (await says(c.p)).selected.slice().sort();
  const want = (ks) => ks.map((k) => refs[k]).sort();
  c.check(
    "keys 1-3 selected by the marquee",
    JSON.stringify(await sel()) === JSON.stringify(want(["1", "2", "3"])),
    await sel(),
  );
  const b4 = await boxOf(refs["4"]);
  await click(c.p, { x: b4[0] + b4[2] / 2, y: b4[1] + b4[3] / 2 }, { kind: c.kind, mods: MOD.shift });
  c.check(
    "Shift-click adds key 4",
    JSON.stringify(await sel()) === JSON.stringify(want(["1", "2", "3", "4"])),
    await sel(),
  );
  // an Alt-marquee round key 2 alone, from a start clear of every shape (a start on a key would drag it): zoomed in
  // about key 2 first (Ctrl and the wheel) so the gaps between keys hold such a start
  const c2 = { x: bs[1][0] + bs[1][2] / 2, y: bs[1][1] + bs[1][3] / 2 };
  for (let i = 0; i < 4; i++) {
    await c.p.send("Input.dispatchMouseEvent", {
      type: "mouseWheel",
      x: c2.x,
      y: c2.y,
      deltaX: 0,
      deltaY: -120,
      modifiers: MOD.ctrl,
    });
    await sleep(120);
  }
  await sleep(300);
  const b2 = await boxOf(refs["2"]);
  const round2 = await roundBox([b2[0], b2[1], b2[0] + b2[2], b2[1] + b2[3]]);
  c.step(`the Alt-marquee round key 2: ${JSON.stringify(round2)}`);
  if (round2 !== null) await drag(c.p, round2.from, round2.to, { kind: c.kind, mods: MOD.alt });
  c.check(
    "an Alt-marquee takes key 2 out",
    JSON.stringify(await sel()) === JSON.stringify(want(["1", "3", "4"])),
    await sel(),
  );
});

const placeChain = scene("skin-editor-place-chain", async (c) => {
  await openEditor(c.p, PKG, { kind: c.kind });
  await mirrorTo(c, false);
  // 6 first: the view goes to the deleted key, and 4's box is read where the view stays
  await takeOut(c, "6");
  const four = await takeOut(c, "4");
  await mirrorTo(c, true);
  await placeWithPen(c, "4");
  const at = inBox(four.box, [
    [0.25, 0.25],
    [0.75, 0.25],
    [0.75, 0.75],
  ]);
  for (const q of at) await click(c.p, q, { kind: c.kind, mods: MOD.ctrl });
  const mid = await says(c.p);
  c.check("key 6 drawn live as a ghost", mid.ghosts > 0, mid.ghosts);
  await c.shot("place-mirrored");
  await click(
    c.p,
    { x: four.box.x + four.box.w * 0.25, y: four.box.y + four.box.h * 0.75 },
    { kind: c.kind, mods: MOD.ctrl },
  );
  await click(c.p, at[0], { kind: c.kind, mods: MOD.ctrl });
  await sleep(300);
  const after = await says(c.p);
  c.step(`after the close: ${JSON.stringify({ hint: after.hint, said: after.said, selected: after.selected })}`);
  await c.shot("place-closed");
  c.check("4 and 6 both placed", (await isPlaced(c.p, "4")) && (await isPlaced(c.p, "6")), [
    await isPlaced(c.p, "4"),
    await isPlaced(c.p, "6"),
  ]);
  c.check("the chain goes past 6", !/next: 6\b/.test(after.hint ?? ""), after.hint);
  const { view } = await savedView(c);
  c.check(
    "keys 4 and 6 in the file",
    Boolean(outlineIn(view, "4")) && Boolean(outlineIn(view, "6")),
    outlinesOf(view).map((o) => o.name),
  );
});

/** The checklist's state in the page: the placing chip's words and buttons, the filter's status, the rows shown, the
 *  element the keys go to (named), whether a menu is open. */
const listState = async (p) =>
  JSON.parse(
    await p.eval(`JSON.stringify((() => {
      const chip = document.querySelector("[data-placing-chip]");
      const a = document.activeElement;
      return {
        chip: chip === null ? null : {
          words: chip.querySelector("[data-placing-words]")?.textContent?.trim() ?? null,
          skip: !!chip.querySelector('button[aria-keyshortcuts="N"]'),
          stop: !!chip.querySelector('button[aria-keyshortcuts="Escape"]'),
        },
        rows: [...document.querySelectorAll('[data-skin-checklist] [role="treeitem"][data-row]')].filter((b) => b.getClientRects().length > 0).map((b) => b.getAttribute("aria-label")),
        status: [...document.querySelectorAll('[data-skin-checklist] [role="status"]')].map((e) => e.textContent.trim()).join(" | ") || null,
        active: a?.getAttribute("aria-label") ?? a?.tagName ?? null,
        menu: !!document.querySelector('[role="menu"]'),
      };
    })())`),
  );

/** Text typed into the element with the keys' focus (the DevTools' text, as a keyboard's characters arrive). */
const typeText = (p, text) => p.send("Input.insertText", { text });

const placeChip = scene("skin-editor-place-chip", async (c) => {
  await openPlain(c);
  await takeOut(c, "6");
  const four = await takeOut(c, "4");
  // Place: the chip at the canvas's foot says what is placed, with Skip (N) and Stop (Escape)
  await placeWithPen(c, "4");
  const armed = await listState(c.p);
  c.check("the placing chip shows while a row is placed", armed.chip !== null, armed.chip);
  c.check(
    "the chip names the row, the tool and the corners",
    /^Placing 4 · Pen · (Sharp corners|Corners [\d.]+ px)$/.test(armed.chip?.words ?? ""),
    armed.chip?.words,
  );
  c.check(
    "the chip offers Skip (N) and Stop (Escape)",
    armed.chip?.skip === true && armed.chip?.stop === true,
    armed.chip,
  );
  await c.shot("chip");
  // N: the row skipped, the chain on to the next, said
  await focusCanvas(c.p);
  await key(c.p, "n");
  const skipped = await says(c.p);
  c.check("N skips the row, said", /^4 skipped · Placing \S+/.test(skipped.said ?? ""), skipped.said);
  // Stop, then 4 placed again and drawn
  await key(c.p, "Escape");
  await key(c.p, "Escape");
  c.check("Stop ends the placing: no chip", (await listState(c.p)).chip === null, (await listState(c.p)).chip);
  await placeWithPen(c, "4");
  await drawPolygon(
    c,
    inBox(four.box, [
      [0.2, 0.2],
      [0.8, 0.2],
      [0.8, 0.8],
      [0.2, 0.8],
    ]),
  );
  // N until the chain stands on 6, then Ctrl+D: the last outline put where 6 is expected, one undo step
  let on = (await listState(c.p)).chip?.words ?? "";
  for (let i = 0; i < 8 && !/^Placing 6\b/.test(on); i++) {
    await focusCanvas(c.p);
    await key(c.p, "n");
    on = (await listState(c.p)).chip?.words ?? "";
  }
  c.check("the chain reaches 6", /^Placing 6\b/.test(on), on);
  await focusCanvas(c.p);
  await key(c.p, "d", MOD.ctrl);
  await sleep(300);
  const put = await says(c.p);
  c.check(
    "Ctrl+D places 6 as the last outline, said",
    /^Key 6 placed as the last outline/.test(put.said ?? ""),
    put.said,
  );
  c.check('Ctrl+D: one undo step, "draw key 6"', (await undoStep(c.p)) === "draw key 6", await undoStep(c.p));
  c.check("6 placed", await isPlaced(c.p, "6", c.kind), null);
  await c.shot("ctrl-d");
  await key(c.p, "Escape");
  await key(c.p, "Escape");
  // the filter: a row's name narrows the list; a word no row holds is reported; Escape brings every row back
  await withRows(c.p, c.kind, async () => {
    const all = (await listState(c.p)).rows;
    const focused = await c.p.eval(
      `(() => { const f = document.querySelector("input[data-skin-filter]"); f?.focus(); return !!f; })()`,
    );
    c.check("the checklist has a filter", focused, null);
    if (!focused) return;
    await typeText(c.p, "ls");
    await sleep(200);
    const ls = (await listState(c.p)).rows;
    c.check(
      "the filter keeps the rows it matches",
      ls.length > 0 && ls.length < all.length && ls.some((r) => /^lsk\b/.test(r ?? "")),
      ls,
    );
    await typeText(c.p, "zzz");
    await sleep(200);
    const none = await listState(c.p);
    c.check("no row matched: said", (none.status ?? "").includes("No row matches"), none.status);
    await c.shot("filter-none");
    await key(c.p, "Escape");
    await sleep(200);
    const back = (await listState(c.p)).rows;
    c.check("Escape clears the filter: every row back", back.length === all.length, [all.length, back.length]);
    // the tree's keys: Up and Down between rows, the selection following; Left to the row's list, Right to its first
    // row (a row's ⋯ is its menu's, by Shift+F10)
    await c.p.eval(`document.querySelector(${JSON.stringify(UI.placed("1"))})?.focus() ?? true`);
    await key(c.p, "ArrowDown");
    const down = await listState(c.p);
    const sel = (await says(c.p)).selected;
    const two = await c.p.eval(
      `document.querySelector('[data-shape][data-name="2"]')?.getAttribute("data-shape") ?? null`,
    );
    c.check(
      "Down: the next row, the selection following",
      down.active === "2, placed" && (two === null || sel.includes(two)),
      [down.active, sel, two],
    );
    await key(c.p, "ArrowLeft");
    const list = await listState(c.p);
    c.check("Left: the row's list", /^Keys, /.test(list.active ?? ""), list.active);
    await key(c.p, "ArrowRight");
    const first = await listState(c.p);
    const firstKey = await c.p.eval(`(() => {
      const rows = [...document.querySelectorAll('[data-skin-checklist] [role="treeitem"]')];
      const keys = rows.findIndex((r) => (r.dataset.node ?? "").startsWith("list:") && r.dataset.node.endsWith("/key"));
      return rows[keys + 1]?.getAttribute("aria-label") ?? null;
    })()`);
    c.check("Right: the list's first row, no menu", first.active === firstKey && !first.menu, [
      first.active,
      firstKey,
      first.menu,
    ]);
  });
});

/** The picture's box (its pixels) of a shape as drawn. */
const bboxOf = async (p, ref) =>
  JSON.parse(
    await p.eval(
      `JSON.stringify((() => { const b = document.querySelector('[data-shape="${ref}"]')?.getBBox(); return b ? [b.x, b.y, b.width, b.height] : null; })())`,
    ),
  );

const snapping = scene("skin-editor-snapping", async (c) => {
  await openEditor(c.p, PKG, { kind: c.kind });
  await mirrorTo(c, false);
  await arm(c.p, "V", c.kind);
  const four = await selectRow(c.p, "4", c.kind);
  const five = await refOf(c.p, "5");
  const [b4, b5] = [await bboxOf(c.p, four), await bboxOf(c.p, five)];
  const s0 = await says(c.p);
  const scale = s0.scale ?? 1;
  // toward key 5 until its right edge stands 2 screen px short of 5's left: a snap within 6 px
  const dx = (b5[0] - (b4[0] + b4[2])) * scale - 2;
  const centre = await toScreen(c.p, [b4[0] + b4[2] / 2, b4[1] + b4[3] / 2]);
  const to = { x: centre.x + dx, y: centre.y + 1 };
  await drag(c.p, centre, to, { kind: c.kind, hold: true });
  const mid = await says(c.p);
  c.check("a guide labelled with its gap", mid.guides > 0 && mid.guideLabels.length > 0, mid);
  await c.shot("snap-guide");
  await release(c.p, to, { kind: c.kind });
  const b4s = await bboxOf(c.p, four);
  const raw = [dx / scale, 1 / scale];
  const moved = [b4s[0] - b4[0], b4s[1] - b4[1]];
  c.check(
    "aligned to the guide, not to the pointer",
    Math.abs(moved[0] - raw[0]) > 0.05 || Math.abs(moved[1] - raw[1]) > 0.05,
    { moved, raw },
  );
  await key(c.p, "z", MOD.ctrl);
  await drag(c.p, centre, to, { kind: c.kind, mods: MOD.ctrl, hold: true });
  const held = await says(c.p);
  c.check("with Ctrl held, no guide", held.guides === 0, held.guides);
  await release(c.p, to, { kind: c.kind, mods: MOD.ctrl });
  const b4c = await bboxOf(c.p, four);
  const free = [b4c[0] - b4[0], b4c[1] - b4[1]];
  c.check("with Ctrl held, at the pointer", Math.abs(free[0] - raw[0]) <= 0.02 && Math.abs(free[1] - raw[1]) <= 0.02, {
    free,
    raw,
  });
});

const nudges = scene("skin-editor-nudges", async (c) => {
  await openEditor(c.p, PKG, { kind: c.kind });
  await mirrorTo(c, false);
  await arm(c.p, "V", c.kind);
  const ref = await selectRow(c.p, "1", c.kind);
  await focusCanvas(c.p);
  const b0 = await bboxOf(c.p, ref);
  const xs = [];
  for (const [mods, d] of [
    [0, 1],
    [MOD.shift, 10],
    [MOD.alt, 0.1],
  ]) {
    const was = await bboxOf(c.p, ref);
    await key(c.p, "ArrowRight", mods);
    await sleep(100);
    const now = await bboxOf(c.p, ref);
    xs.push([d, h2(now[0] - was[0])]);
  }
  c.check(
    "arrows 1, Shift 10, Alt 0.1 px",
    xs.every(([d, got]) => Math.abs(got - d) <= 0.011),
    xs,
  );
  c.check("a run of nudges one step", (await undoStep(c.p)) !== null, await undoStep(c.p));
  await key(c.p, "z", MOD.ctrl);
  const back = await bboxOf(c.p, ref);
  c.check("one undo takes the whole run back", Math.abs(back[0] - b0[0]) <= 0.005, [back[0], b0[0]]);
  const scrolled = await c.p.eval("[scrollX, scrollY, document.scrollingElement?.scrollTop ?? 0].join(',')");
  c.check("the page never scrolls", scrolled === "0,0,0", scrolled);
});

const zoom = scene("skin-editor-zoom", async (c) => {
  await openPlain(c);
  const ref = await selectRow(c.p, "5", c.kind);
  await arm(c.p, "A", c.kind);
  const size0 = (await marksOf(c.p, ref)).find((m) => m.role === "point")?.box;
  const b = await bboxOf(c.p, ref);
  const at = await toScreen(c.p, [b[0] + b[2] / 2, b[1] + b[3] / 2]);
  await pointer(c.p, "mouse", "move", at);
  const under0 = await toPicture(c.p, at);
  for (let i = 0; i < 40; i++) {
    const z = Number((await says(c.p)).zoom);
    if (z >= 64) break;
    await c.p.send("Input.dispatchMouseEvent", {
      type: "mouseWheel",
      x: at.x,
      y: at.y,
      deltaX: 0,
      deltaY: -120,
      modifiers: MOD.ctrl,
    });
    await sleep(60);
  }
  const s = await says(c.p);
  c.check("zoomed to 64×", Number(s.zoom) >= 64, s.zoom);
  const under = await toPicture(c.p, at);
  c.check("the point under the pointer stays under it", gap(under, under0) * Number(s.zoom) <= 1, { under0, under });
  const size = (await marksOf(c.p, ref)).find((m) => m.role === "point")?.box;
  c.check("marks keep their screen size", size0 && size && Math.abs(size[2] - size0[2]) <= 1, [size0, size]);
  await c.shot("zoom-64");
  // a pan (Space held and a drag), then back to the fit
  await c.p.send("Input.dispatchKeyEvent", { type: "keyDown", key: " ", code: "Space", windowsVirtualKeyCode: 32 });
  await drag(c.p, at, { x: at.x - 40, y: at.y - 20 }, { kind: "mouse" });
  await c.p.send("Input.dispatchKeyEvent", { type: "keyUp", key: " ", code: "Space", windowsVirtualKeyCode: 32 });
  await focusCanvas(c.p);
  await key(c.p, "0");
  const back = await says(c.p);
  c.check("the selection kept through zoom and pan", back.selected.includes(ref), back.selected);
});

const touch = scene("skin-editor-touch", async (c) => {
  c.kind = "touch";
  await openPlain(c, PKG, "touch");
  if ((await says(c.p)).readOnly) throw new Error("the editor opened read-only: the window is a phone's");
  const { ref, box } = await takeOut(c, "1");
  await placeWithPen(c, "1");
  const at = inBox(box, [
    [0.25, 0.25],
    [0.75, 0.25],
    [0.75, 0.75],
    [0.25, 0.75],
  ]);
  await click(c.p, at[0], { kind: "touch" });
  // a press held still: the loupe after 150 ms
  await pointer(c.p, "touch", "down", at[1]);
  await sleep(300);
  const held = await says(c.p);
  c.check("the loupe under a finger held still", held.loupe, held.loupe);
  await c.shot("touch-loupe");
  // the same press led past the 8 px slop: a smooth point
  for (let i = 1; i <= 6; i++) await pointer(c.p, "touch", "move", { x: at[1].x + i * 3, y: at[1].y });
  await pointer(c.p, "touch", "up", { x: at[1].x + 18, y: at[1].y });
  await click(c.p, at[2], { kind: "touch" });
  await click(c.p, at[3], { kind: "touch" });
  await doubleClick(c.p, at[2], { kind: "touch" });
  await click(c.p, at[0], { kind: "touch" });
  // each a finger's target: its box with the kit's hit band (`::after`), as the matrix's target rule reads a control
  const steppers = JSON.parse(
    await c.p.eval(
      `JSON.stringify([${JSON.stringify(UI.prevPoint)}, ${JSON.stringify(UI.nextPoint)}].map((s) => {
        const el = document.querySelector(s);
        if (el === null) return null;
        const r = el.getBoundingClientRect();
        const a = getComputedStyle(el, "::after");
        const out = (v) => (a.content === "none" || a.position !== "absolute" ? 0 : Math.max(0, -(parseFloat(v) || 0)));
        return [r.width + out(a.left) + out(a.right), r.height + out(a.top) + out(a.bottom)];
      }))`,
    ),
  );
  c.check(
    "the point steppers shown, 44 px targets",
    steppers.every((s) => s !== null && s[0] >= 44 && s[1] >= 44),
    steppers,
  );
  await c.shot("touch-closed");
  const { view, schema } = await savedView(c);
  const one = outlineIn(view, "1");
  c.five(schema, "forms as tapped: a corner, a smooth point, a toggled corner, a corner", () => [
    one.ring.map((q) => pointOf(q).kind).join(" ") === "corner smooth smooth corner",
    one.ring,
  ]);
  c.step(`key 1 (${ref}) drawn by a finger`);
});

const saveReopen = scene("skin-editor-save-reopen", async (c) => {
  await openPlain(c);
  const corners = await softKeyCorners(c);
  const ref = await selectRow(c.p, "lsk", c.kind);
  await arm(c.p, "A", c.kind);
  const p0 = await pointNear(c, ref, corners[0]);
  await drag(c.p, p0, { x: p0.x + 6, y: p0.y + 2 }, { kind: c.kind, mods: MOD.ctrl });
  await arm(c.p, "V", c.kind);
  await key(c.p, "Escape");
  await key(c.p, "Escape");
  await key(c.p, "0");
  const before = await canvasCrop(c.p);
  const saved = await savedView(c, {}, true);
  await key(c.p, "0");
  const after = await canvasCrop(c.p);
  const d = pixelsApart(before, after);
  if (d.count > CROP_PIXELS) {
    c.keep("before-saving", before);
    c.keep("reopened", after);
  }
  c.check("the canvas as it was before saving", d.count <= CROP_PIXELS, d);
  await backToSkins(c.p, saved.id, c.kind);
  const again = await exported(c.host, saved.id);
  const was = zipMembers(saved.bytes).get("skin.json")?.toString("utf8");
  const now = zipMembers(again.bytes).get("skin.json")?.toString("utf8");
  c.check("the reopened package's rings as saved", was === now, "skin.json differs");
});

/** The box (whole pixels, a few inside the outline) of key `name` in a /5 view: where an imported shape of that key
 *  lies clear of its neighbours. */
function insideOf(view, name, inset = 4) {
  const pts = (outlineIn(view, name)?.ring ?? []).map((q) => pointOf(q).at);
  if (pts.length === 0) throw new Error(`the view places no key ${name}`);
  const xs = pts.map((q) => q[0]);
  const ys = pts.map((q) => q[1]);
  return [
    Math.ceil(Math.min(...xs)) + inset,
    Math.ceil(Math.min(...ys)) + inset,
    Math.floor(Math.max(...xs)) - inset,
    Math.floor(Math.max(...ys)) - inset,
  ];
}

/** The import's fixture for a /5 view of rh-20's grey front (624 × 1020), each named shape inside its own key's box so
 *  the copy saves: one shape of each kind named after a key (a rect for 1, a circle for *, an ellipse for #, a polygon
 *  for 0, a path under nested transforms for 5); the refused (a key the phone lacks, two shapes of one name, a path of
 *  two subpaths, a self-crossing shape); and a shape of no known kind, left alone. With the rings each named shape
 *  should become (`expect`). */
export function importFixture(view) {
  const [ax, ay, bx, by] = insideOf(view, "1");
  const one = [
    [ax, ay, 4],
    [bx, ay, 4],
    [bx, by, 4],
    [ax, by, 4],
  ];
  const [sx0, sy0, sx1, sy1] = insideOf(view, "*");
  const r = Math.floor(Math.min(sx1 - sx0, sy1 - sy0) / 2);
  const [scx, scy] = [Math.round((sx0 + sx1) / 2), Math.round((sy0 + sy1) / 2)];
  const star = [
    [scx - r, scy - r, r],
    [scx + r, scy - r, r],
    [scx + r, scy + r, r],
    [scx - r, scy + r, r],
  ];
  const [hx0, hy0, hx1, hy1] = insideOf(view, "#");
  const [zx0, zy0, zx1, zy1] = insideOf(view, "0");
  const zero = [
    [zx0, zy0],
    [zx1, zy0],
    [zx1, zy1],
    [zx0, zy1],
  ];
  const [fx0, fy0, fx1, fy1] = insideOf(view, "5");
  // key 5: a path of half its size, at the origin, under translate(its corner) scale(2)
  const [hw, hh] = [Math.floor((fx1 - fx0) / 2), Math.floor((fy1 - fy0) / 2)];
  const five = [
    [fx0, fy0],
    [fx0 + 2 * hw, fy0],
    [fx0 + 2 * hw, fy0 + 2 * hh],
    [fx0, fy0 + 2 * hh],
  ];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 624 1020" width="624" height="1020">
  <rect id="key-1" x="${ax}" y="${ay}" width="${bx - ax}" height="${by - ay}" rx="4"/>
  <circle id="key-star" cx="${scx}" cy="${scy}" r="${r}"/>
  <ellipse id="key-hash" cx="${(hx0 + hx1) / 2}" cy="${(hy0 + hy1) / 2}" rx="${(hx1 - hx0) / 2}" ry="${(hy1 - hy0) / 2}"/>
  <polygon id="key-0" points="${zero.map((q) => q.join(",")).join(" ")}"/>
  <g transform="translate(${fx0} ${fy0})"><g transform="scale(2)"><path inkscape:label="key-5" d="M 0 0 L ${hw} 0 L ${hw} ${hh} L 0 ${hh} Z"/></g></g>
  <rect id="key-11" x="10" y="10" width="20" height="20"/>
  <rect id="key-7a" inkscape:label="key-7" x="160" y="800" width="60" height="30"/>
  <rect id="key-7b" inkscape:label="key-7" x="160" y="840" width="60" height="30"/>
  <path id="key-8" d="M 280 800 L 330 800 L 330 830 Z M 335 800 L 340 800 L 340 805 Z"/>
  <path id="key-9" d="M 380 800 L 440 830 L 440 800 L 380 830 Z"/>
  <rect id="logo" x="300" y="60" width="40" height="20"/>
</svg>
`;
  return { svg, expect: { 1: one, "*": star, 0: zero, 5: five } };
}

/** Whether two rings are the same points in the same order, from whichever point either starts. */
function sameRing(a, b) {
  if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
  const key = (q) => JSON.stringify(Array.isArray(q) ? q : [q.at, q.in ?? null, q.out ?? null]);
  const [ka, kb] = [a.map(key), b.map(key)];
  return ka.some((_, k) => ka.every((x, i) => x === kb[(i + k) % kb.length]));
}

const importSvg = scene("skin-editor-import-svg", async (c) => {
  await openPlain(c);
  const was = (await exportedBuiltIn(c)).view;
  const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-import-"));
  try {
    const file = join(dir, "rh-20-front.svg");
    const fixture = importFixture(was);
    writeFileSync(file, fixture.svg);
    await c.shot("import-before");
    await pressOn(c.p, UI.more, "", c.kind);
    await pressOn(c.p, '[role="menuitem"]', "Import outlines from SVG…", c.kind);
    await until(
      () => c.p.eval(`!!document.querySelector(${JSON.stringify(UI.importFile)})`),
      10000,
      "the import's file input",
    );
    const { root } = await c.p.send("DOM.getDocument", { depth: 1 });
    const { nodeId } = await c.p.send("DOM.querySelector", { nodeId: root.nodeId, selector: UI.importFile });
    await c.p.send("DOM.setFileInputFiles", { nodeId, files: [file] });
    await until(
      () => c.p.eval(`document.querySelectorAll(${JSON.stringify(UI.importRow)}).length > 0`),
      30000,
      "the import's list",
    );
    const rows = JSON.parse(
      await c.p.eval(
        `JSON.stringify([...document.querySelectorAll(${JSON.stringify(UI.importRow)})].map((e) => [e.getAttribute("data-import-row"), e.textContent.trim()]))`,
      ),
    );
    const of = (k) => rows.filter(([w]) => w === k).map(([, t]) => t);
    c.check(
      "the preview drawn over the canvas",
      await c.p.eval(`!!document.querySelector(${JSON.stringify(UI.importPreview)})`),
      false,
    );
    c.check(
      "replaced: 1, *, #, 0 and 5",
      ["key-1", "key-star", "key-hash", "key-0", "key-5"].every((n) => of("replaced").some((t) => t.includes(n))),
      rows,
    );
    c.check(
      "refused, each with its reason: 11, the two 7s, 8 and 9",
      ["key-11", "key-7", "key-8", "key-9"].every((n) => of("refused").some((t) => t.includes(n))),
      of("refused"),
    );
    c.check(
      "the RH-20's missing key named",
      of("refused").some((t) => /no key 11/.test(t)),
      of("refused"),
    );
    c.check(
      "logo left alone",
      of("left").some((t) => t.includes("logo")),
      of("left"),
    );
    await c.shot("import-preview");
    // Import is the dialog's footer button, beside Cancel
    await pressExactly(c.p, UI.importFooter, "Import", c.kind);
    await until(
      () => c.p.eval(`!document.querySelector(${JSON.stringify(UI.importDialog)})`),
      10000,
      "the import's dialog closed",
    );
    const step = await undoStep(c.p);
    c.check("the import one undo step", /import/i.test(step ?? ""), step);
    await c.shot("import-after");
    const { view, schema } = await savedView(c);
    const same = (n) =>
      JSON.stringify(outlineIn(view, n)?.ring ?? null) === JSON.stringify(outlineIn(was, n)?.ring ?? null);
    c.check(
      "keys not named kept as they were (2, 3, lsk, 7, 8, 9)",
      ["2", "3", "lsk", "7", "8", "9"].every(same),
      "changed",
    );
    for (const [name, what] of [
      ["1", "a rect of radius 4: four rounded corners"],
      ["*", "a circle: a square of its radius"],
      ["0", "a polygon: its corners"],
      ["5", "a path under nested transforms: the transforms applied"],
    ])
      c.five(schema, `key ${name}: ${what}`, () => [
        sameRing(outlineIn(view, name)?.ring, fixture.expect[name]),
        { got: outlineIn(view, name)?.ring, want: fixture.expect[name] },
      ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

/** *Export outlines as SVG…* (the host's `savedAs`: the browser's download, or the save dialog answered). */
const exportSvg = scene("skin-editor-export-svg", async (c) => {
  await openPlain(c);
  const out = await c.host.savedAs(".svg", async () => {
    await pressOn(c.p, UI.more, "", c.kind);
    await pressOn(c.p, '[role="menuitem"]', "Export outlines as SVG…", c.kind);
  });
  const svg = out.bytes.toString("utf8");
  c.check("an SVG drawing", svg.includes("<svg"), svg.slice(0, 120));
  c.check("key 1's outline in it, named as the import reads it", svg.includes('id="key-1"'), svg.slice(0, 600));
  c.check("no picture in it", !/<image\b/.test(svg), "an <image>");
  // a browser's download: said in the editor's live region; where a save dialog placed it: in sight, the app's message
  const said = await until(
    async () => {
      const s = (await says(c.p)).said;
      if (s !== null && s.startsWith("Outlines exported")) return s;
      const shown = await c.p.eval(
        `[...document.querySelectorAll("[data-sonner-toast]")].map((t) => t.textContent).find((t) => t.includes("Saved to ")) ?? null`,
      );
      return shown;
    },
    30000,
    "the line after the export",
  ).catch(() => null);
  if (out.to === null) {
    c.check("the line says the outlines were exported", said?.startsWith("Outlines exported"), said);
  } else {
    c.check(
      "the line says the folder and the name",
      said?.includes(`Saved to ${dirname(out.to)} as ${basename(out.to)}`),
      said,
    );
    const ask = out.asked.find((a) => String(a.pick).startsWith("save "));
    c.check("the dialog proposes the view's own name", /^save rh-20-.+\.svg$/.test(ask?.pick ?? ""), ask ?? null);
    c.check("in the Downloads folder first", /[\\/]Downloads$/i.test(ask?.dir ?? ""), ask ?? null);
  }
  await c.shot("exported");
});

/** The moves of the phone shown, each `{ to, x, y }` at its middle (client pixels), and its pose
 *  (`window.__ngfxe.moves()`, `state().phone.pose`). */
const movesShown = async (p) =>
  JSON.parse(
    await p.eval(
      `JSON.stringify({ moves: window.__ngfxe?.moves?.() ?? null, pose: window.__ngfxe?.state()?.phone?.pose ?? null })`,
    ),
  );

/** Where the shape `ref` (`key:4`) is on the screen: its box, or null where it is not drawn. */
const shapeBox = async (p, ref) =>
  JSON.parse(
    await p.eval(`(() => {
      const r = document.querySelector(${JSON.stringify(UI.shape(ref))})?.getBoundingClientRect();
      return JSON.stringify(r === undefined ? null : { x: r.x, y: r.y, w: r.width, h: r.height });
    })()`),
  );

/** The ref of the canvas's shape of the key named `name` (`key:4`), or null. */
const keyRef = (p, name) =>
  p.eval(
    `document.querySelector(${JSON.stringify(`[data-skin-canvas] [data-shape^="key:"][data-name="${name}"]`)})?.getAttribute("data-shape") ?? null`,
  );

/** The structure's row `node`: whether it is there, selected, and whole in its tree's sight (the scroll area it is in). */
const rowSeen = async (p, node) =>
  JSON.parse(
    await p.eval(`(() => {
      const row = document.querySelector(${JSON.stringify(UI.treeRow(node))});
      if (row === null) return JSON.stringify({ row: false });
      let area = row.parentElement;
      while (area !== null && !/(auto|scroll)/.test(getComputedStyle(area).overflowY)) area = area.parentElement;
      const r = row.getBoundingClientRect();
      const a = (area ?? document.documentElement).getBoundingClientRect();
      return JSON.stringify({
        row: true,
        selected: row.getAttribute("aria-selected") === "true",
        inSight: r.top >= a.top - 0.5 && r.bottom <= a.bottom + 0.5,
      });
    })()`),
  );

/** Whether the shape `ref` is whole within the canvas's box on the screen. */
const shapeInCanvas = (p, ref) =>
  p.eval(`(() => {
    const s = document.querySelector(${JSON.stringify(UI.shape(ref))})?.getBoundingClientRect();
    const c = document.querySelector(${JSON.stringify(UI.canvas)})?.getBoundingClientRect();
    if (s === undefined || c === undefined) return false;
    return s.left >= c.left && s.top >= c.top && s.right <= c.right && s.bottom <= c.bottom;
  })()`);

/** Locks or unlocks the keys' list (under a finger, from its ⋯ menu). */
async function lockKeys(c, on) {
  await withRows(c.p, c.kind, async () => {
    const own = await c.p.eval(
      `(document.querySelector(${JSON.stringify(UI.lock("keys"))})?.getClientRects().length ?? 0) > 0`,
    );
    if (own) await pressOn(c.p, UI.lock("keys"), "", c.kind);
    else {
      await pressOn(c.p, 'button[aria-label="More for Keys"]', "", c.kind);
      await pressOn(c.p, '[role="menuitem"]', on ? "Lock Keys" : "Unlock Keys", c.kind);
    }
  });
}

/** What the canvas has selected (`key:4`), or null. */
const selectedNow = (p) => p.eval(`document.querySelector("[data-selected]")?.getAttribute("data-selected") ?? null`);

const structure = scene("skin-editor-structure", async (c) => {
  // the demo core's curved package (`?core=demo&skins=curves`), its front; the mirror off
  await openPlain(c, "demo-curves");
  const seven = await keyRef(c.p, "7");
  if (seven === null) throw new Error("no key 7 drawn on the canvas");
  const node = (ref) => `shape:${ref}`;
  // the structure scrolled away from key 7's row, then key 7 clicked on the canvas: its row selected, back in sight
  await c.p.eval(`(() => {
    const row = document.querySelector(${JSON.stringify(UI.treeRow(node(seven)))});
    let area = row?.parentElement ?? null;
    while (area !== null && !/(auto|scroll)/.test(getComputedStyle(area).overflowY)) area = area.parentElement;
    if (area !== null) area.scrollTop = row.offsetTop > area.clientHeight ? 0 : area.scrollHeight;
    return true;
  })()`);
  const box = await shapeBox(c.p, seven);
  if (box === null) throw new Error("key 7 not drawn");
  await click(c.p, { x: box.x + box.w / 2, y: box.y + box.h / 2 }, { kind: c.kind });
  const shown = await until(
    async () => {
      const r = await rowSeen(c.p, node(seven));
      return r.selected && r.inSight ? r : null;
    },
    5000,
    "key 7's row selected and in sight",
  ).catch(() => rowSeen(c.p, node(seven)));
  c.check(
    "a key clicked on the canvas: its row selected and brought into the structure's sight",
    shown.selected && shown.inSight,
    shown,
  );
  c.check(
    "the focus left on the canvas",
    await c.p.eval(`document.activeElement === document.querySelector(${JSON.stringify(UI.canvas)})`),
  );
  await c.shot("canvas-click-reveals-row");
  // zoomed in about the picture's top, key 7 out of the canvas's sight: its row pressed brings it back
  const canvas = JSON.parse(
    await c.p.eval(`JSON.stringify(document.querySelector(${JSON.stringify(UI.canvas)}).getBoundingClientRect())`),
  );
  if (c.kind === "mouse") await pointer(c.p, "mouse", "move", { x: canvas.x + canvas.width / 2, y: canvas.y + 40 });
  await focusCanvas(c.p);
  for (let i = 0; i < 4; i++) await key(c.p, "+");
  await key(c.p, "Escape");
  await sleep(200);
  c.check("key 7 out of the canvas's sight, zoomed in about the top", !(await shapeInCanvas(c.p, seven)));
  await withRows(c.p, c.kind, () => pressOn(c.p, UI.placed("7"), "", c.kind));
  const back = await until(async () => (await shapeInCanvas(c.p, seven)) || null, 5000, "key 7 in sight").catch(
    () => false,
  );
  c.check("its row pressed: key 7 brought into the canvas's sight", back === true);
  await c.shot("row-press-shows-shape");
  // the keys locked: a click on key 7 takes nothing, keeps the selection and says so
  await focusCanvas(c.p);
  await key(c.p, "0");
  await lockKeys(c, true);
  const selected = await selectedNow(c.p);
  const again = await shapeBox(c.p, seven);
  if (again === null) throw new Error("key 7 not drawn once locked");
  await click(c.p, { x: again.x + again.w / 2, y: again.y + again.h / 2 }, { kind: c.kind });
  const words = await says(c.p);
  c.check(
    "the keys locked, a click on key 7 says so",
    (words.hint ?? "").includes("Keys are locked: unlock them in Structure to edit them"),
    words.hint,
  );
  c.check("the keys locked, a click on key 7 keeps the selection", (await selectedNow(c.p)) === selected, [
    await selectedNow(c.p),
    selected,
  ]);
  await c.shot("locked-keys-click");
  await lockKeys(c, false);
  // mirror mode on, key 4's row pressed: its partner 6's row marked
  await mirrorTo(c, true);
  const six = await keyRef(c.p, "6");
  await withRows(c.p, c.kind, () => pressOn(c.p, UI.placed("4"), "", c.kind));
  const partner = await withRows(c.p, c.kind, () =>
    c.p.eval(`document.querySelector(${JSON.stringify(UI.partnerRow)})?.getAttribute("data-node") ?? null`),
  );
  c.check("mirror mode on, key 4 selected: its partner 6's row marked", six !== null && partner === node(six), [
    partner,
    six,
  ]);
  await c.shot("partner-row");
});

const poses = scene("skin-poses", async (c) => {
  // the demo core's two-pose phone (`?core=demo&skins=poses`), started from Home
  await pressOn(c.p, 'button[aria-label="Start Two-pose phone"]', "", c.kind);
  await until(() => c.p.eval(`!!document.querySelector("[data-phone-keys]")`), 60000, "the phone's keys");
  const closed = await movesShown(c.p);
  c.check("the phone's moves shown", Array.isArray(closed.moves) && closed.moves.length > 0, closed);
  await c.shot("poses-closed");
  const open = closed.moves?.find((m) => m.to === "open");
  if (open === undefined) throw new Error(`no move to open: ${JSON.stringify(closed)}`);
  await click(c.p, open, { kind: c.kind });
  const opened = await until(
    async () => {
      const s = await movesShown(c.p);
      return s.pose === "open" ? s : null;
    },
    10000,
    "the phone open",
  );
  c.check("the move opened the phone", opened.pose === "open", opened.pose);
  const said = await until(
    () => c.p.eval(`/The phone is open/.test(document.body.innerText) || null`),
    5000,
    "the notice",
  ).catch(() => false);
  c.check('the notice "The phone is open"', said === true, said);
  c.check("the open view's move back to closed", opened.moves?.some((m) => m.to === "closed") === true, opened.moves);
  await c.shot("poses-open");
  const shut = opened.moves?.find((m) => m.to === "closed");
  if (shut === undefined) throw new Error("no move to closed in the open view");
  await click(c.p, shut, { kind: c.kind });
  const back = await until(
    async () => {
      const s = await movesShown(c.p);
      return s.pose === "closed" ? s : null;
    },
    10000,
    "the phone closed",
  );
  c.check("the move closed it again", back.pose === "closed", back.pose);
  await c.shot("poses-closed-again");
});

/** A zip of `files` (name → bytes) as a package container takes it: each member deflated, or `stored` (method 0, as the
 *  app's own export writes them and the demo core alone reads). */
function zipOf(files, { stored = false } = {}) {
  const table = new Int32Array(256).map((_, n) => {
    let v = n;
    for (let k = 0; k < 8; k++) v = v & 1 ? 0xedb88320 ^ (v >>> 1) : v >>> 1;
    return v;
  });
  const crc = (b) => {
    let v = -1;
    for (const x of b) v = table[(v ^ x) & 0xff] ^ (v >>> 8);
    return (v ^ -1) >>> 0;
  };
  const locals = [];
  const central = [];
  let at = 0;
  for (const [name, data] of Object.entries(files)) {
    const n = Buffer.from(name);
    const body = stored ? Buffer.from(data) : deflateRawSync(data);
    const method = stored ? 0 : 8;
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt16LE(method, 8);
    head.writeUInt32LE(crc(data), 14);
    head.writeUInt32LE(body.length, 18);
    head.writeUInt32LE(data.length, 22);
    head.writeUInt16LE(n.length, 26);
    const dir = Buffer.alloc(46);
    dir.writeUInt32LE(0x02014b50, 0);
    dir.writeUInt16LE(20, 4);
    dir.writeUInt16LE(20, 6);
    dir.writeUInt16LE(method, 10);
    dir.writeUInt32LE(crc(data), 16);
    dir.writeUInt32LE(body.length, 20);
    dir.writeUInt32LE(data.length, 24);
    dir.writeUInt16LE(n.length, 28);
    dir.writeUInt32LE(at, 42);
    locals.push(head, n, body);
    central.push(dir, n);
    at += 30 + n.length + body.length;
  }
  const cd = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(central.length / 2, 8);
  end.writeUInt16LE(central.length / 2, 10);
  end.writeUInt32LE(cd.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...locals, cd, end]);
}

const svgSkin = scene("skin-svg", async (c) => {
  await openEditor(c.p, "demo-svg", { kind: c.kind });
  const href = await c.p.eval(`document.querySelector(${JSON.stringify(UI.picture)})?.getAttribute("href") ?? null`);
  c.check("the SVG picture drawn as an image", href !== null, href);
  for (let i = 0; i < 10 && Number((await says(c.p)).zoom) < 4; i++)
    await pressOn(c.p, 'button[aria-label="Zoom in"]', "", c.kind);
  const rendering = await c.p.eval(
    `getComputedStyle(document.querySelector(${JSON.stringify(UI.picture)})).imageRendering`,
  );
  c.check("sharp at 4×: no pixelated drawing of a vector", rendering !== "pixelated", rendering);
  await c.shot("svg-4x");
  // a key's row (the frame's and the displays' rows come first)
  const first = await c.p.eval(
    `document.querySelector('[data-skin-checklist] [role="treeitem"][aria-label$=", placed"][data-row^="key:"]')?.getAttribute("aria-label")?.replace(", placed", "") ?? null`,
  );
  if (first === null) throw new Error("the SVG demo places no key");
  const { box } = await takeOut(c, first);
  await placeWithPen(c, first);
  await drawPolygon(
    c,
    inBox(box, [
      [0.2, 0.2],
      [0.8, 0.2],
      [0.8, 0.8],
      [0.2, 0.8],
    ]),
  );
  const { view, manifest, id } = await savedView(c);
  c.check(
    `key ${first} drawn in the SVG skin's copy`,
    Boolean(outlineIn(view, first)),
    outlinesOf(view).map((o) => o.name),
  );
  // the copy with a script in its picture: refused in words on import
  const members = zipMembers((await exported(c.host, id)).bytes);
  const pic = view?.picture?.file ?? manifest?.looks?.[0]?.views?.[0]?.picture?.file;
  const svg = members.get(pic)?.toString("utf8") ?? "";
  members.set(pic, Buffer.from(svg.replace(/<\/svg>\s*$/, `<script>alert(1)</script></svg>`)));
  members.set(
    "skin.json",
    Buffer.from(JSON.stringify({ ...manifest, id: `${id}-script`, title: `${String(manifest.title)} script` })),
  );
  const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-svg-"));
  try {
    const file = join(dir, `${id}-script.ngfxe-skin`);
    // stored, as the app's own export writes a package: the only container the demo core reads
    writeFileSync(file, zipOf(Object.fromEntries(members), { stored: true }));
    const words = `[...document.querySelectorAll('[role="alert"], [role="status"], [data-sonner-toast]')].map((e) => e.textContent).join(" | ")`;
    await c.host.importFrom(file);
    // the import's own words (the export's toasts already there), the file name removed from them: the refusal names
    // the script, not the file holding it
    const named = `${id}-script`;
    let said = null;
    await until(
      async () => {
        said = await c.p.eval(words);
        return (said ?? "").includes(named) || null;
      },
      30000,
      "the import's words",
    ).catch(() => null);
    const reason = (said ?? "").split(named).join("");
    c.check("a picture with a script refused, in words", /script/i.test(reason), said);
    await c.shot("svg-refused");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  // on the phone's page: Home, the demo phone started, its skin the drawing (drawn as an image)
  await pressExactly(c.p, "header button", "All phones", c.kind);
  await pressOn(c.p, 'button[aria-label="Start Demo phone"]', "", c.kind);
  await until(() => c.p.eval(`!!document.querySelector("[data-phone-keys]")`), 60000, "the phone's keys");
  const drawn = await until(
    () =>
      c.p.eval(
        `[...document.images].some((i) => i.complete && i.naturalWidth > 0 && /\\.svg($|[?#])|^blob:|^data:image\\/svg/.test(i.currentSrc || i.src)) || null`,
      ),
    15000,
    "the drawing on the phone's page",
  ).catch(() => false);
  c.check("the phone's page draws the SVG skin as an image", drawn === true, drawn);
  await c.shot("svg-on-the-phone");
});

/** How many frames the drawing scene drags through, and the longest a frame may take once the drag runs, ms (60 Hz is
 *  16.7 ms a frame; one dropped makes 33). */
const DRAG_FRAMES = 90;
const FRAME_MS = 25;

const smoothToDraw = scene("skin-editor-frames", async (c) => {
  // the largest view: rh-37's front, its first look
  await openPlain(c, "rh-37");
  const first = await c.p.eval(
    `document.querySelector('[data-skin-checklist] [role="treeitem"][aria-label$=", placed"][data-row^="key:"]')?.getAttribute("aria-label")?.replace(", placed", "") ?? null`,
  );
  if (first === null) throw new Error("rh-37 places no key");
  const ref = await selectRow(c.p, first, c.kind);
  await arm(c.p, "A", c.kind);
  const pt = (await marksOf(c.p, ref)).find((m) => m.role === "point");
  if (pt === undefined) throw new Error(`${ref} shows no point`);
  const shapes = await c.p.eval("document.querySelectorAll('[data-shape]').length");
  // a slow drag, a move each frame, its frames recorded from the press
  const rec = await frames(c.p, [UI.selectedOf(ref), UI.shape(ref)]);
  await pointer(c.p, c.kind, "down", pt, MOD.ctrl);
  for (let i = 1; i <= DRAG_FRAMES; i++) {
    const at = { x: pt.x + 20 * Math.sin((i / DRAG_FRAMES) * Math.PI), y: pt.y + i / 10 };
    if (c.kind === "touch") await pointer(c.p, "touch", "move", at, MOD.ctrl);
    else
      await c.p.send("Input.dispatchMouseEvent", {
        type: "mouseMoved",
        x: at.x,
        y: at.y,
        button: "left",
        buttons: 1,
        modifiers: MOD.ctrl,
      });
    await c.p.eval("new Promise((ok) => requestAnimationFrame(() => ok(true)))");
  }
  await release(c.p, { x: pt.x, y: pt.y + DRAG_FRAMES / 10 }, { kind: c.kind, mods: MOD.ctrl });
  const t = frameTimes(await rec.stop(), 3, FRAME_MS);
  c.step(`${String(shapes)} outlines; ${String(t.gaps.length)} frames, the longest ${t.worst.toFixed(1)} ms`);
  c.check(`no frame over ${String(FRAME_MS)} ms once the drag runs`, t.long.length === 0, {
    long: t.long.map((g) => Math.round(g)),
    worst: t.worst,
  });
});

/** Built-in packages of phones every build offers, each opened on its first look's front; the ground's three settings. */
const BUILT_INS = ["nhl-4jx", "npl-5", "rh-20", "rh-37", "rm-37"];
const GROUNDS = [
  ["checker", "Checkerboard"],
  ["light", "Stage, light"],
  ["dark", "Stage, dark"],
];

/** Sets the canvas's ground by its menu (the Ground menu, or the View popover's) and waits. */
async function groundTo(c, ground, words) {
  if (await c.p.eval(`document.querySelector('${UI.canvas}')?.getAttribute("data-ground") === "${ground}"`)) return;
  const viaGround = await c.p.eval(
    `[...document.querySelectorAll("button")].some((b) => b.textContent.trim() === "Ground" && b.getClientRects().length > 0)`,
  );
  await pressOn(c.p, viaGround ? "button" : 'button[aria-label="View"]', viaGround ? "Ground" : "", c.kind);
  await pressOn(c.p, '[role="menuitemradio"], [role="radio"]', words, c.kind);
  await until(
    () => c.p.eval(`document.querySelector('${UI.canvas}')?.getAttribute("data-ground") === "${ground}"`),
    5000,
    `the ground ${ground}`,
  );
  // the choice closes its menu; an Escape here would drop the selection and its marks
  await until(() => c.p.eval(`!document.querySelector('[role="menu"]')`), 5000, "the ground's menu closed");
}

const marks = scene("skin-editor-marks", async (c) => {
  const counts = {};
  for (const id of BUILT_INS) {
    await openEditor(c.p, id, { kind: c.kind });
    // the first placed key, its points and handles shown, one point selected
    const first = await c.p.eval(
      `document.querySelector('[data-skin-checklist] [role="treeitem"][aria-label$=", placed"][data-row^="key:"]')?.getAttribute("aria-label")?.replace(", placed", "") ?? null`,
    );
    if (first === null) throw new Error(`${id}: no key placed`);
    const ref = await selectRow(c.p, first, c.kind);
    await arm(c.p, "A", c.kind);
    const pt = (await marksOf(c.p, ref)).find((m) => m.role === "point");
    if (pt !== undefined) await click(c.p, pt, { kind: c.kind });
    for (const [ground, words] of GROUNDS) {
      await groundTo(c, ground, words);
      const found = await c.shot(`${id}-${ground}`);
      for (const rule of ["mark-contrast", "mark-overlap"]) {
        const n = found.filter((f) => f.rule === rule).length;
        if (n > 0) counts[`${id} ${ground} ${rule}`] = n;
      }
    }
    await pressOn(c.p, 'button[aria-label="Back to Skin editor"]', "", c.kind);
  }
  c.step(`${String(BUILT_INS.length * GROUNDS.length)} shots of the marks`);
  c.check(
    "every mark cased, at 3:1 or more and clear of the panels, on every picture and ground",
    Object.keys(counts).length === 0,
    counts,
  );
});

// ---- the Structure panel (the demo core's curved package: one picture look of four views) ----

/** The package the Structure panel's scenes edit: the demo core's curved package (`skins=curves`). */
const CURVES = "demo-curves";

/** A row of the Structure panel's trees by its node (`package`, `look:0`, `view:0/1`, `list:0/0/key`,
 *  `shape:key:4`), and where a press takes it: its own line (its `li` holds its children too). */
const nodeRow = (node) => `[data-node="${node}"]`;
const nodeLine = (node) => `[data-node="${node}"] > div`;

/** In the page: the Structure panel as it stands — the package tree's rows (node, words, selected, shown), the view
 *  part's selected rows and its partner's, the canvas's selection, the crumbs' words, the element the keys go to,
 *  a menu's items, a dialog's title, the properties' first words, the live region. */
const structureNow = async (p) =>
  JSON.parse(
    await p.eval(`JSON.stringify((() => {
      const q = (s) => document.querySelector(s);
      const a = document.activeElement;
      const rows = (s) => [...document.querySelectorAll(s)];
      return {
        pkg: rows('[data-skin-package-tree] [role="treeitem"]').map((e) => ({
          node: e.getAttribute("data-node"),
          words: e.getAttribute("aria-label"),
          selected: e.getAttribute("aria-selected") === "true",
          current: e.hasAttribute("data-current"),
          open: e.getAttribute("aria-expanded"),
        })),
        rowsSelected: rows('[data-skin-checklist] [role="treeitem"][aria-selected="true"]').map((e) => e.getAttribute("aria-label")),
        partner: rows('[data-skin-checklist] [role="treeitem"][data-partner]').map((e) => e.getAttribute("aria-label")),
        canvas: rows("[data-selected]").map((e) => e.getAttribute("data-selected")),
        crumbs: rows("[data-skin-crumbs] button").map((e) => e.getAttribute("aria-label")),
        active: a?.getAttribute("aria-label") ?? a?.getAttribute("data-node") ?? a?.tagName ?? null,
        activeNode: a?.getAttribute("data-node") ?? null,
        menu: rows('[role="menu"] [role^="menuitem"]').map((e) => (e.textContent.trim() + (e.matches("[data-disabled], [aria-disabled='true']") ? " (off)" : "") + (e.getAttribute("aria-checked") === "true" ? " (checked)" : ""))),
        dialog: q('[role="dialog"] h2, [role="alertdialog"] h2')?.textContent?.trim() ?? null,
        properties: (() => {
          // its words, then each field's name and value (a field's value is no text of the page)
          const e = q("[data-properties]");
          if (!e) return null;
          const values = [...e.querySelectorAll("input, select, textarea")].map((f) => (f.getAttribute("aria-label") ?? f.labels?.[0]?.textContent?.trim() ?? f.id ?? "") + "=" + f.value);
          return (e.innerText.replace(/\\s+/g, " ").trim().slice(0, 160) + " | " + values.join(" ")).slice(0, 700);
        })(),
        lookFields: !!q("[data-look-fields]"),
        said: q('[data-skin-canvas] [aria-live="polite"]')?.textContent?.trim() ?? null,
        hint: q("[data-skin-hint]")?.textContent?.trim() ?? null,
        undo: q('button[aria-label="Undo"]')?.getAttribute("data-step") ?? null,
        panels: q("[data-panels]")?.getAttribute("data-panels") ?? null,
        over: rows("[data-panel-over]").map((e) => e.getAttribute("data-panel-over")),
      };
    })())`),
  );

/** Whether the row `sel` lies whole in the part of its scroller that shows (its tree scrolled to it). */
const rowInSight = (p, sel) =>
  p.eval(`(() => {
    const e = document.querySelector(${JSON.stringify(sel)});
    if (!e) return false;
    let s = e.parentElement;
    while (s && !/auto|scroll/.test(getComputedStyle(s).overflowY)) s = s.parentElement;
    const r = (e.firstElementChild ?? e).getBoundingClientRect();
    const v = (s ?? document.documentElement).getBoundingClientRect();
    return r.top >= v.top - 1 && r.bottom <= v.bottom + 1;
  })()`);

/** The middle of the canvas's drawing of the shape `ref` (screen). */
const shapeMiddle = async (p, ref) =>
  JSON.parse(
    await p.eval(
      `JSON.stringify((() => { const r = document.querySelector('[data-shape="${ref}"]')?.getBoundingClientRect(); return r ? { x: r.x + r.width / 2, y: r.y + r.height / 2 } : null; })())`,
    ),
  );

/** The view part's tree scrolled to its top (its first rows in sight). */
const treeToTop = (p) =>
  p.eval(`(() => {
    let s = document.querySelector('[data-skin-checklist] [role="tree"]');
    while (s && !/auto|scroll/.test(getComputedStyle(s).overflowY)) s = s.parentElement;
    if (s) s.scrollTop = 0;
    return true;
  })()`);

/** A key pressed on whatever has the keyboard's focus (the DevTools' key events). */
const pressKey = (p, name, mods = 0) => key(p, name, mods);

const structureSelect = scene("skin-structure-select", async (c) => {
  await openEditor(c.p, CURVES, { kind: c.kind });
  await mirrorTo(c, false);
  // a row pressed: its shape selected on the canvas, the row selected, the properties the key's
  const seven = await keyRef(c.p, "7");
  await pressOn(c.p, UI.placed("7"), "", c.kind);
  await sleep(200);
  let s = await structureNow(c.p);
  c.check("a row pressed selects its shape on the canvas", s.canvas.length === 1 && s.canvas[0] === seven, [
    seven,
    s.canvas,
  ]);
  c.check(
    "the row pressed is the row selected",
    JSON.stringify(s.rowsSelected) === JSON.stringify(["7, placed"]),
    s.rowsSelected,
  );
  // a part's head is a section label, in capitals on the page
  c.check("the properties show the key", /\bKey 7\b/i.test(s.properties ?? ""), s.properties);
  // a shape pressed on the canvas whose row lies out of sight: its row selected and brought into sight, the keys left
  // on the canvas
  await treeToTop(c.p);
  const far = (
    await c.p.eval(
      `[...document.querySelectorAll('[data-skin-checklist] [role="treeitem"][data-node^="shape:key:"]')].map((e) => e.getAttribute("aria-label")).at(-1) ?? null`,
    )
  )?.replace(", placed", "");
  const farSel = UI.placed(far ?? "");
  c.check("a key row out of sight with the tree at its top", far !== null && !(await rowInSight(c.p, farSel)), far);
  const ref = await keyRef(c.p, far ?? "");
  const at = await shapeMiddle(c.p, ref);
  await arm(c.p, "V", c.kind);
  await click(c.p, at, { kind: c.kind });
  await sleep(400);
  s = await structureNow(c.p);
  c.check("a shape pressed on the canvas: its row selected", s.rowsSelected.includes(`${far}, placed`), s.rowsSelected);
  c.check("its row brought into sight", await rowInSight(c.p, farSel), far);
  c.check(
    "the keys left on the canvas",
    await c.p.eval(`document.activeElement === document.querySelector(${JSON.stringify(UI.canvas)})`),
    s.active,
  );
  await c.shot("canvas-to-row");
  // the package's row: its details in the properties; the look's: its fields; a view's: it shown
  await pressOn(c.p, `[data-skin-package-tree] ${nodeLine("package")}`, "", c.kind);
  await sleep(250);
  s = await structureNow(c.p);
  c.check(
    "the package's row selected: the properties its details",
    s.pkg.find((r) => r.node === "package")?.selected === true &&
      /The skin/i.test(s.properties ?? "") &&
      /=Demo curves\b/.test(s.properties ?? ""),
    s.properties,
  );
  await pressOn(c.p, `[data-skin-package-tree] ${nodeLine("look:0")}`, "", c.kind);
  await sleep(250);
  s = await structureNow(c.p);
  c.check("the look's row: the properties its fields", s.lookFields, s.properties);
  await pressOn(c.p, `[data-skin-package-tree] ${nodeLine("view:0/1")}`, "", c.kind);
  await sleep(400);
  s = await structureNow(c.p);
  c.check(
    "a view's row: that view shown, its crumb and its row the current",
    s.crumbs.includes("View: Back") && s.pkg.find((r) => r.node === "view:0/1")?.current === true,
    [s.crumbs, s.pkg.filter((r) => r.current).map((r) => r.node)],
  );
  c.check("the view shown: the properties its own", /Side=back\b/i.test(s.properties ?? ""), s.properties);
  await pressOn(c.p, `[data-skin-package-tree] ${nodeLine("view:0/0")}`, "", c.kind);
  await sleep(400);
  // the selection's mirror partner marked: key 4 under the mirror, 6 its partner
  await mirrorTo(c, true);
  await pressOn(c.p, UI.placed("4"), "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  c.check(
    "under the mirror the partner's row marked",
    JSON.stringify(s.partner) === JSON.stringify(["6, placed"]),
    s.partner,
  );
  await c.shot("partner");
});

const structureKeys = scene("skin-structure-keys", async (c) => {
  await openEditor(c.p, CURVES, { kind: c.kind });
  await mirrorTo(c, false);
  const focusRow = (sel) => c.p.eval(`document.querySelector(${JSON.stringify(sel)})?.focus() ?? false`);
  // the view part: Up and Down walk the rows, the selection following
  await focusRow(UI.placed("1"));
  await pressKey(c.p, "ArrowDown");
  let s = await structureNow(c.p);
  const two = await keyRef(c.p, "2");
  c.check("Down: the next row, the selection following", s.active === "2, placed" && s.canvas.includes(two), [
    s.active,
    s.canvas,
  ]);
  await pressKey(c.p, "ArrowUp");
  s = await structureNow(c.p);
  c.check("Up: the row before", s.active === "1, placed", s.active);
  await pressKey(c.p, "Home");
  s = await structureNow(c.p);
  c.check("Home: the first row", s.active === "the frame, placed", s.active);
  await pressKey(c.p, "End");
  s = await structureNow(c.p);
  const last = await c.p.eval(
    `[...document.querySelectorAll('[data-skin-checklist] [role="treeitem"]')].filter((e) => e.getClientRects().length > 0).at(-1)?.getAttribute("aria-label") ?? null`,
  );
  c.check("End: the last row", s.active === last, [s.active, last]);
  // a list's row: Left folds it, Right opens it, Right again its first row
  await focusRow(nodeRow("list:0/0/key"));
  await pressKey(c.p, "ArrowLeft");
  const keysOpen = () =>
    c.p.eval(`document.querySelector('[data-node="list:0/0/key"]')?.getAttribute("aria-expanded") ?? null`);
  c.check("Left on a list: folded", (await keysOpen()) === "false", await keysOpen());
  await pressKey(c.p, "ArrowRight");
  c.check("Right on a list: opened", (await keysOpen()) === "true", await keysOpen());
  await pressKey(c.p, "ArrowRight");
  s = await structureNow(c.p);
  c.check("Right again: its first row", s.active === "1, placed", s.active);
  // Shift+F10: the row's ⋯ menu, Escape its row again
  await pressKey(c.p, "F10", MOD.shift);
  await sleep(300);
  s = await structureNow(c.p);
  c.check(
    "Shift+F10: the row's menu",
    s.menu.some((m) => /Zoom to/.test(m)),
    s.menu,
  );
  await pressKey(c.p, "Escape");
  await sleep(200);
  s = await structureNow(c.p);
  c.check("Escape: the menu shut, the row's keys again", s.menu.length === 0 && s.active === "1, placed", [
    s.menu,
    s.active,
  ]);
  // the package tree: Down from the package to the look and its views, Enter shows one, Left to its look, Home
  await focusRow(`[data-skin-package-tree] ${nodeRow("package")}`);
  await pressKey(c.p, "ArrowDown");
  s = await structureNow(c.p);
  c.check("the package tree: Down to the look", s.activeNode === "look:0", s.activeNode);
  await pressKey(c.p, "ArrowDown");
  await pressKey(c.p, "ArrowDown");
  s = await structureNow(c.p);
  c.check("Down again: its second view", s.activeNode === "view:0/1", s.activeNode);
  await pressKey(c.p, "Enter");
  await sleep(400);
  s = await structureNow(c.p);
  c.check("Enter: that view shown", s.crumbs.includes("View: Back"), s.crumbs);
  await pressKey(c.p, "ArrowLeft");
  s = await structureNow(c.p);
  c.check("Left: its look", s.activeNode === "look:0", s.activeNode);
  await pressKey(c.p, "F10", MOD.shift);
  await sleep(300);
  s = await structureNow(c.p);
  c.check(
    "Shift+F10 on a look: its menu",
    s.menu.some((m) => /Rename/.test(m)),
    s.menu,
  );
  await pressKey(c.p, "Escape");
  await sleep(250);
  s = await structureNow(c.p);
  c.check("Escape: the look's menu shut, its row's keys again", s.menu.length === 0 && s.activeNode === "look:0", [
    s.menu,
    s.activeNode ?? s.active,
  ]);
  await pressKey(c.p, "Home");
  s = await structureNow(c.p);
  c.check("Home: the package", s.activeNode === "package", s.activeNode);
  await focusRow(`[data-skin-package-tree] ${nodeRow("view:0/0")}`);
  await pressKey(c.p, "Enter");
  await sleep(300);
});

const structureLists = scene("skin-structure-lists", async (c) => {
  await openEditor(c.p, CURVES, { kind: c.kind });
  await mirrorTo(c, false);
  const list = nodeLine("list:0/0/key");
  // from the list's ⋯, or where a mouse shows it the glyph after its words that undoes a state (Show, Unlock)
  const act = async (words) => {
    const glyph = `${list} button[aria-label="${words}"]`;
    const own = await c.p.eval(`(document.querySelector(${JSON.stringify(glyph)})?.getClientRects().length ?? 0) > 0`);
    if (own) await pressOn(c.p, glyph, "", c.kind);
    else {
      await pressOn(c.p, `${list} button[aria-label="More for Keys"]`, "", c.kind);
      await pressOn(c.p, '[role="menuitem"]', words, c.kind);
    }
    await sleep(300);
  };
  const keysDrawn = () => c.p.eval(`document.querySelectorAll('[data-skin-canvas] [data-shape^="key:"]').length`);
  const words = () =>
    c.p.eval(`document.querySelector('[data-node="list:0/0/key"]')?.getAttribute("aria-label") ?? ""`);
  const drawn = await keysDrawn();
  // the eye: the keys hidden on the canvas, said in the row, and back
  await act("Hide Keys");
  c.check("Hide Keys: no key drawn on the canvas", (await keysDrawn()) === 0, [drawn, await keysDrawn()]);
  c.check("the list's row says hidden", /hidden/.test(await words()), await words());
  await c.shot("keys-hidden");
  await act("Show Keys");
  c.check("Show Keys: every key drawn again", (await keysDrawn()) === drawn, [drawn, await keysDrawn()]);
  // the lock: a key pressed on the canvas is not taken, the row still selects it
  await act("Lock Keys");
  c.check("the list's row says locked", /locked/.test(await words()), await words());
  const five = await keyRef(c.p, "5");
  await arm(c.p, "V", c.kind);
  await focusCanvas(c.p);
  await key(c.p, "Escape");
  await click(c.p, await shapeMiddle(c.p, five), { kind: c.kind });
  await sleep(300);
  let s = await structureNow(c.p);
  c.check("a locked key pressed on the canvas is not taken", !s.canvas.includes(five), s.canvas);
  c.step(`a locked key pressed: hint ${JSON.stringify(s.hint)}, said ${JSON.stringify(s.said)}`);
  await act("Unlock Keys");
  c.check("Unlock Keys: the row no longer locked", !/locked/.test(await words()), await words());
  // its ⋯'s Place: the list's next name not placed, placed with the Pen
  await act("Place volup");
  const chip = await c.p.eval(`document.querySelector("[data-placing-words]")?.textContent?.trim() ?? null`);
  c.check("the list's Place: its next name placed with the Pen", /^Placing volup · Pen/.test(chip ?? ""), chip);
  await focusCanvas(c.p);
  await key(c.p, "Escape");
  await key(c.p, "Escape");
});

const structureMenus = scene("skin-structure-menus", async (c) => {
  await openEditor(c.p, CURVES, { kind: c.kind });
  await mirrorTo(c, false);
  const tree = "[data-skin-package-tree]";
  const open = async (sel) => {
    await pressOn(c.p, sel, "", c.kind);
    await until(() => c.p.eval(`!!document.querySelector('[role="menu"]')`), 5000, `${sel}'s menu`);
    return (await structureNow(c.p)).menu;
  };
  // a menu shut and the mouse led off the page (a button it rests on shows a tooltip over the row below): no tooltip
  // left by the focus the menu returns; the focus let go after, so the next menu's ⋯ can be pressed either way
  const shut = async (what) => {
    await key(c.p, "Escape");
    await pointer(c.p, "mouse", "move", { x: 0, y: 0 });
    await sleep(400);
    const tip = await c.p.eval(`document.querySelector('[role="tooltip"]')?.textContent?.trim() ?? null`);
    c.check(`${what} shut by Escape: no tooltip left over the rows`, tip === null, [
      tip,
      (await structureNow(c.p)).active,
    ]);
    if (tip !== null) await c.shot(`tooltip-after-${what.replace(/[^a-z0-9]+/gi, "-").toLowerCase()}`);
    await c.p.eval(`document.activeElement?.blur?.() ?? true`);
    await sleep(250);
  };
  let m = await open(`${tree} ${nodeLine("package")} button[aria-label^="More for "]`);
  c.check(
    "the package's ⋯: its details, a picture look, a look like Grey, a generic look, a 3D model look off",
    m.some((x) => /^Skin details/.test(x)) &&
      m.some((x) => /^Picture look from a file/.test(x)) &&
      m.some((x) => /^Like Grey/.test(x)) &&
      m.some((x) => /^Generic look/.test(x)) &&
      m.some((x) => /^3D model look.*\(off\)$/.test(x)),
    m,
  );
  await shut("the package's ⋯");
  m = await open(`${tree} ${nodeLine("look:0")} button[aria-label^="More for "]`);
  c.check(
    "a look's ⋯: show, rename, duplicate, add a view, its kind, move, delete (one look: no move, no delete)",
    ["Show on the canvas", "Rename", "Duplicate", "Add view", "Generic look"].every((w) =>
      m.some((x) => x.startsWith(w)),
    ) &&
      m.some((x) => /^Move up.*\(off\)$/.test(x)) &&
      m.some((x) => /^Delete look.*\(off\)$/.test(x)),
    m,
  );
  await shut("a look's ⋯");
  m = await open(`${tree} ${nodeLine("view:0/0")} button[aria-label^="More for "]`);
  c.check(
    "a view's ⋯: show, copy outlines, duplicate as another side, delete",
    ["Show on the canvas", "Copy outlines from", "Duplicate as another side", "Delete view"].every((w) =>
      m.some((x) => x.startsWith(w)),
    ),
    m,
  );
  await shut("a view's ⋯");
  // the breadcrumb: the looks (Grey checked) and the views, one chosen shown
  m = await open('button[data-crumb="look"]');
  c.check(
    "the look's crumb: the looks, Grey checked, and the add-look items",
    m.some((x) => /^Grey.*\(checked\)$/.test(x)) && m.some((x) => /^Generic look/.test(x)),
    m,
  );
  await shut("the look's crumb");
  m = await open('button[data-crumb="view"]');
  c.check(
    "the view's crumb: the four views, Front checked, and Add view",
    ["Front", "Back", "Left", "Right"].every((w) => m.some((x) => x.startsWith(w))) &&
      m.some((x) => /^Front.*\(checked\)$/.test(x)) &&
      m.some((x) => /^Add view/.test(x)),
    m,
  );
  await pressOn(c.p, UI.viewItem, "Left", c.kind);
  await sleep(400);
  let s = await structureNow(c.p);
  c.check(
    "a view chosen in the crumb: shown, its row current",
    s.crumbs.includes("View: Left") && s.pkg.find((r) => r.node === "view:0/2")?.current === true,
    [s.crumbs, s.pkg.filter((r) => r.current).map((r) => r.node)],
  );
  await showView(c.p, "Front", c.kind);
  // a right-click on a look's row opens its menu too (a mouse's)
  if (c.kind === "mouse") {
    const at = JSON.parse(
      await c.p.eval(
        `JSON.stringify((() => { const r = document.querySelector('${tree} ${nodeLine("look:0")}').getBoundingClientRect(); return { x: r.x + 30, y: r.y + r.height / 2 }; })())`,
      ),
    );
    await pointer(c.p, "mouse", "move", at);
    for (const type of ["mousePressed", "mouseReleased"])
      await c.p.send("Input.dispatchMouseEvent", {
        type,
        x: at.x,
        y: at.y,
        button: "right",
        buttons: type === "mousePressed" ? 2 : 0,
        clickCount: 1,
      });
    await sleep(300);
    s = await structureNow(c.p);
    c.check(
      "a right-click on a look's row: its menu",
      s.menu.some((x) => x.startsWith("Rename")),
      s.menu,
    );
    await shut("a look's right-click menu");
  }
  // each dialog opened and given up by Cancel: nothing changed
  const was = await c.p.eval("window.__ngfxe?.skinEditor?.text?.() ?? null");
  const dialog = async (menuSel, item, hook, title) => {
    await pressOn(c.p, menuSel, "", c.kind);
    await pressOn(c.p, '[role="menuitem"]', item, c.kind);
    const shown = await until(() => c.p.eval(`!!document.querySelector(${JSON.stringify(hook)})`), 5000, hook).catch(
      () => false,
    );
    s = await structureNow(c.p);
    c.check(`${item}: its dialog`, shown === true && title.test(s.dialog ?? ""), s.dialog);
    await c.shot(hook.replace(/[^a-z-]/g, ""));
    await pressExactly(c.p, '[role="dialog"] button, [role="alertdialog"] button', "Cancel", c.kind);
    await sleep(250);
  };
  await dialog(
    `${tree} ${nodeLine("package")} button[aria-label^="More for "]`,
    "Picture look from a file",
    "[data-add-picture-look]",
    /^Add a picture look$/,
  );
  await dialog(
    `${tree} ${nodeLine("look:0")} button[aria-label^="More for "]`,
    "Add view",
    "[data-add-view]",
    /^Add a view to Grey$/,
  );
  await dialog(
    `${tree} ${nodeLine("view:0/1")} button[aria-label^="More for "]`,
    "Copy outlines from",
    "[data-copy-outlines]",
    /^Copy outlines$/,
  );
  await dialog(
    `${tree} ${nodeLine("view:0/0")} button[aria-label^="More for "]`,
    "Delete view",
    "[data-ask-first]",
    /^Delete Grey's Front\?$/,
  );
  s = await structureNow(c.p);
  c.check(
    "every dialog given up: nothing to undo, the package as it was",
    !s.undo && (await c.p.eval("window.__ngfxe?.skinEditor?.text?.() ?? null")) === was,
    s.undo,
  );
  // a look renamed in place: the field takes the keys, Escape puts it back
  await pressOn(c.p, `${tree} ${nodeLine("look:0")} button[aria-label^="More for "]`, "", c.kind);
  await pressOn(c.p, '[role="menuitem"]', "Rename", c.kind);
  await sleep(300);
  const field = `${tree} input[aria-label="The look's title"]`;
  c.check(
    "Rename: the look's title in place",
    await c.p.eval(`!!document.querySelector(${JSON.stringify(field)})`),
    null,
  );
  c.check(
    "the field takes the keys",
    await c.p.eval(`document.activeElement === document.querySelector(${JSON.stringify(field)})`),
    (await structureNow(c.p)).active,
  );
  await c.shot("rename");
  await c.p.eval(`document.querySelector(${JSON.stringify(field)})?.focus() ?? true`);
  await key(c.p, "Escape");
  await sleep(200);
  c.check(
    "Escape: the field gone, the title as it was",
    !(await c.p.eval(`!!document.querySelector(${JSON.stringify(field)})`)) &&
      (await structureNow(c.p)).pkg.some((r) => /^Grey,/.test(r.words ?? "")),
    null,
  );
});

const structurePanels = scene("skin-structure-panels", async (c) => {
  await openEditor(c.p, CURVES, { kind: c.kind });
  const wide = await c.p.eval("innerWidth");
  let s = await structureNow(c.p);
  c.check(`at ${String(wide)} px both panels stand as columns`, s.panels === "open", s.panels);
  // each folded by hand alone, and shown again
  await pressOn(c.p, UI.foldChecklist, "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  c.check(
    "Fold the structure: its rail, the properties standing",
    s.panels === "one" && (await c.p.eval(`!!document.querySelector(${JSON.stringify(UI.showChecklist)})`)),
    s.panels,
  );
  // the fold kept: the editor opened again, still folded
  await pressOn(c.p, "button", "Back to Skin editor", c.kind);
  await sleep(300);
  await openEditor(c.p, CURVES, { kind: c.kind });
  c.check(
    "the fold kept as the editor opens again",
    await c.p.eval(`!!document.querySelector(${JSON.stringify(UI.showChecklist)})`),
    null,
  );
  await pressOn(c.p, UI.showChecklist, "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  c.check("Show the structure: a column again", s.panels === "open" && s.over.length === 0, [s.panels, s.over]);
  // a narrow window: the properties on their rail, shown over the canvas, closed by Escape, their rail, their Close
  await c.p.send("Emulation.setDeviceMetricsOverride", {
    width: 820,
    height: 1180,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await sleep(600);
  s = await structureNow(c.p);
  c.check(
    "at 820 px: the structure a column, the properties a rail",
    s.panels === "one" && (await c.p.eval(`!!document.querySelector(${JSON.stringify(UI.showProperties)})`)),
    s.panels,
  );
  await c.shot("820");
  for (const [how, shut] of [
    ["Escape", () => key(c.p, "Escape")],
    ["its rail", () => pressOn(c.p, UI.showProperties, "", c.kind)],
    ["its Close", () => pressOn(c.p, UI.closeProperties, "", c.kind)],
  ]) {
    // from shut: each way tried on the panel just shown (a way that failed leaves it shown: Close shuts it)
    if ((await structureNow(c.p)).over.includes("right")) await pressOn(c.p, UI.closeProperties, "", c.kind);
    await sleep(200);
    await pressOn(c.p, UI.showProperties, "", c.kind);
    await sleep(300);
    s = await structureNow(c.p);
    const shown = s.over.includes("right");
    if (how === "Escape") {
      c.check(
        "the properties shown over the canvas take the keys",
        await c.p.eval(`!!document.activeElement?.closest('[data-panel-over="right"]')`),
        s.active,
      );
      await c.shot("properties-over");
    }
    c.step(`the properties shown over the canvas from their rail: the keys go to ${JSON.stringify(s.active)}`);
    await shut();
    await sleep(300);
    s = await structureNow(c.p);
    c.check(`the properties over the canvas, closed by ${how}`, shown && !s.over.includes("right"), [
      shown,
      s.over,
      s.active,
    ]);
  }
  // the structure folded by hand at 820: the properties take the single column; shown again, the structure takes its
  // column back and the properties go to their rail, reported
  const railed = () => c.p.eval(`!!document.querySelector(${JSON.stringify(UI.showProperties)})`);
  await pressOn(c.p, UI.foldChecklist, "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  c.check("at 820 the structure folded: the properties take the column", !(await railed()) && s.over.length === 0, [
    s.panels,
    s.over,
  ]);
  await pressOn(c.p, UI.showChecklist, "", c.kind);
  await sleep(400);
  s = await structureNow(c.p);
  const told = await c.p.eval(
    `[...document.querySelectorAll("[aria-live]")].map((e) => e.textContent.trim()).filter(Boolean).join(" | ")`,
  );
  c.check(
    "Show the structure at 820: its column back, the properties on their rail, said",
    s.over.length === 0 && (await railed()) && /properties on their rail/i.test(told),
    [s.panels, s.over, told],
  );
  await c.shot("820-structure-back");
  // narrower: both rails; the structure over the canvas with the keys, closed by Escape (the keys back on its rail's
  // button) and by a row's press
  await c.p.send("Emulation.setDeviceMetricsOverride", {
    width: 700,
    height: 1000,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await sleep(600);
  s = await structureNow(c.p);
  c.check("at 700 px: both panels rails", s.panels === "folded", s.panels);
  await pressOn(c.p, UI.showChecklist, "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  c.check(
    "the structure shown over the canvas takes the keys",
    s.over.includes("left") && (await c.p.eval(`!!document.activeElement?.closest('[data-panel-over="left"]')`)),
    [s.over, s.active],
  );
  await key(c.p, "Escape");
  await sleep(300);
  s = await structureNow(c.p);
  c.check(
    "Escape: the structure shut, the keys on its rail's button",
    !s.over.includes("left") && s.active === "Show the structure",
    [s.over, s.active],
  );
  await pressOn(c.p, UI.showChecklist, "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  const shown = s.over.includes("left");
  await c.shot("structure-over");
  await pressOn(c.p, UI.placed("5"), "", c.kind);
  await sleep(300);
  s = await structureNow(c.p);
  c.check("the structure over the canvas, closed by a row's press", shown && !s.over.includes("left"), [shown, s.over]);
  await c.p.send("Emulation.clearDeviceMetricsOverride");
});

/** A small drawing to pick as a dialog's picture (a look added from a file, a look made a picture look, a view added):
 *  a phone's body and its screen, 520 × 1280. */
const SIDE_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" width="520" height="1280" viewBox="0 0 520 1280">' +
  '<rect x="20" y="20" width="480" height="1240" rx="80" fill="#5a6270"/>' +
  '<rect x="90" y="140" width="340" height="300" fill="#9fbf8f"/></svg>';

/** The structure's changes, each from the menu that offers it, checked as made and shot: a look duplicated, moved by
 *  its menu and by Alt+Down, renamed in place, made generic (asked first; a colour typed, one it cannot take reported),
 *  made a picture look again from a picked file; a view added and duplicated as another side; outlines copied into a
 *  view that places none, which is then asked first before it is deleted; a key renamed; a look deleted (asked first);
 *  looks added from the package's +; then every change undone, the package as it was. */
const structureChanges = scene("skin-structure-changes", async (c) => {
  await openEditor(c.p, CURVES, { kind: c.kind });
  await mirrorTo(c, false);
  const tree = "[data-skin-package-tree]";
  const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-structure-"));
  const picture = join(dir, "side.svg");
  writeFileSync(picture, SIDE_SVG);
  try {
    const now = () => structureNow(c.p);
    // the package's rows in words, less which look and view are shown (an undo need not show what it showed)
    const rowsNow = async () => (await now()).pkg.map((r) => (r.words ?? "").replace(/, shown$/, ""));
    const looks = async () => (await now()).pkg.filter((r) => /^look:/.test(r.node ?? "")).map((r) => r.words);
    const views = async (l) =>
      (await now()).pkg.filter((r) => (r.node ?? "").startsWith(`view:${String(l)}/`)).map((r) => r.words);
    const more = (node) => `${tree} ${nodeLine(node)} button[aria-label^="More for "]`;
    const menuItem = async (opener, words) => {
      await pressOn(c.p, opener, "", c.kind);
      await until(() => c.p.eval(`!!document.querySelector('[role="menu"]')`), 5000, "the menu");
      await pressOn(c.p, '[role="menuitem"], [role="menuitemradio"]', words, c.kind);
      await sleep(300);
    };
    const up = (hook) => until(() => c.p.eval(`!!document.querySelector(${JSON.stringify(hook)})`), 5000, hook);
    const shut = () =>
      until(
        () => c.p.eval(`!document.querySelector('[role="dialog"], [role="alertdialog"]')`),
        5000,
        "the dialog closed",
      );
    const button = (sel, words) => pressExactly(c.p, sel, words, c.kind);
    const pick = async (sel) => {
      const { root } = await c.p.send("DOM.getDocument", { depth: 1 });
      const { nodeId } = await c.p.send("DOM.querySelector", { nodeId: root.nodeId, selector: sel });
      await c.p.send("DOM.setFileInputFiles", { nodeId, files: [picture] });
      await until(
        () =>
          c.p.eval(`!!document.querySelector('[data-picture-in] [role="status"], [data-picture-in] [role="alert"]')`),
        10000,
        "the picture read",
      );
      // its credit, without which the dialog's button stays off: reported before it is typed
      const why = JSON.parse(
        await c.p.eval(`JSON.stringify((() => {
          const d = document.querySelector('[role="dialog"]');
          const credit = d?.querySelector('[data-picture-in] input:not([type="file"])');
          const off = d?.querySelector('button[type="submit"]');
          return {
            marked: !!credit && (credit.required || credit.getAttribute("aria-required") === "true"),
            said: /needs? (a |its )?credit|credit (is )?needed|credit first/i.test(d?.innerText ?? ""),
            off: off?.disabled ?? null,
          };
        })())`),
      );
      c.check(
        `${String(await c.p.eval(`document.querySelector('[role="dialog"] h2')?.textContent ?? ""`))}: says its credit is needed before its button works`,
        !why.off || why.marked || why.said,
        why,
      );
      await typeInto('[role="dialog"] [data-picture-in] input:not([type="file"])', "a test drawing, 2026");
      await sleep(200);
    };
    const typeInto = async (sel, text) => {
      await c.p.eval(
        `(() => { const f = document.querySelector(${JSON.stringify(sel)}); f?.focus(); f?.select?.(); return !!f; })()`,
      );
      await c.p.send("Input.insertText", { text });
    };
    /** Where the keys went after a change: the element with the focus (BODY when none has it). */
    const keysOn = async () => {
      const s = await now();
      return s.activeNode ?? s.active;
    };
    const was = await rowsNow();
    c.step(`the package: ${JSON.stringify(was)}`);

    // a look duplicated from its ⋯: the copy shown, its row selected, said
    await menuItem(more("look:0"), "Duplicate");
    let s = await now();
    c.check("Duplicate: a second look, like Grey", (await looks()).length === 2, await looks());
    c.check(
      "the copy shown, its row selected",
      s.pkg.some((r) => r.node === "look:1" && r.selected && /shown$/.test(r.words ?? "")),
      s.pkg.map((r) => `${r.node} ${String(r.selected)} ${r.words}`),
    );
    c.check("the copy said", /added/.test(s.said ?? ""), s.said);
    c.check("the keys go on from the copy's row", (await keysOn()) === "look:1", await keysOn());
    await c.shot("look-duplicated");

    // the looks' order: Move up from the copy's ⋯, Alt+Down on its row back
    await menuItem(more("look:1"), "Move up");
    c.check("Move up: the copy first", /^Grey copy,/.test((await looks())[0] ?? ""), await looks());
    await c.p.eval(`document.querySelector('${tree} [data-node="look:0"]')?.focus() ?? false`);
    await key(c.p, "ArrowDown", MOD.alt);
    await sleep(300);
    c.check("Alt+Down on its row: the copy second again", /^Grey copy,/.test((await looks())[1] ?? ""), await looks());
    c.check("the keys stay on the row moved", (await keysOn()) === "look:1", await keysOn());

    // the copy renamed in place from its ⋯: the field takes the keys, Enter keeps it
    await menuItem(more("look:1"), "Rename");
    await up(`${tree} input[aria-label="The look's title"]`);
    c.check(
      "Rename: the title's field has the keys",
      await c.p.eval(`document.activeElement?.getAttribute("aria-label") === "The look's title"`),
      await keysOn(),
    );
    await typeInto(`${tree} input[aria-label="The look's title"]`, "Silver");
    await c.shot("look-renaming");
    await key(c.p, "Enter");
    await sleep(300);
    s = await now();
    c.check("Enter: the look called Silver", /^Silver,/.test((await looks())[1] ?? ""), await looks());
    c.step(`renamed: properties ${JSON.stringify(s.properties)}`);

    // a picture look made generic: asked first (its views, outlines and pictures would go), then its colours
    await menuItem(more("look:1"), "Generic look");
    await up("[data-ask-first]");
    s = await now();
    c.check("Make it generic: asked first", /^Make Silver a generic look\?$/.test(s.dialog ?? ""), s.dialog);
    await c.shot("kind-asked");
    await button("[data-ask-first]", "Make it generic");
    await shut();
    s = await now();
    c.check("Silver a generic look", /^Silver, a generic look/.test((await looks())[1] ?? ""), await looks());
    c.check(
      "its colours in the properties",
      await c.p.eval(`!!document.querySelector("[data-look-colours]")`),
      s.properties,
    );
    c.check("the keys not lost to the page after the ask", !/^BODY$/.test(String(await keysOn())), await keysOn());
    const part = JSON.parse(
      await c.p.eval(`JSON.stringify((() => {
        const v = document.querySelector("[data-skin-checklist]");
        return {
          nothing: v?.getAttribute("data-nothing-placed") ?? null,
          filter: !!v?.querySelector('input[type="search"], [role="searchbox"]'),
          rows: v?.querySelectorAll('[role="treeitem"]').length ?? 0,
          words: (v?.innerText ?? "").replace(/\\s+/g, " ").trim().slice(0, 160),
        };
      })())`),
    );
    c.check(
      "a generic look's view part says it places nothing: no filter, no rows",
      part.nothing === "generic" && !part.filter && part.rows === 0,
      part,
    );
    await c.shot("look-generic");
    // a colour the field cannot take: said, not dropped unsaid; one it can, kept
    const body = '[data-look-colours] input[aria-label="Body"], [data-look-colours] input';
    await typeInto(body, "red");
    await key(c.p, "Tab");
    await sleep(300);
    const refused = JSON.parse(
      await c.p.eval(`JSON.stringify((() => {
        const f = document.querySelector(${JSON.stringify(body)});
        const said = [...document.querySelectorAll('[aria-live], [role="alert"], [role="status"], [data-skin-hint]')].map((e) => e.textContent.trim()).filter(Boolean);
        return { value: f?.value ?? null, invalid: f?.getAttribute("aria-invalid") ?? null, said };
      })())`),
    );
    c.check(
      'a colour the field cannot take ("red") said, not dropped unsaid',
      refused.invalid === "true" || refused.value === "red" || refused.said.some((w) => /colour|#rrggbb/i.test(w)),
      refused,
    );
    await typeInto(body, "#c0c0c0");
    await key(c.p, "Tab");
    await sleep(300);
    c.check(
      "#c0c0c0 kept as Body",
      (await c.p.eval(`document.querySelector(${JSON.stringify(body)})?.value ?? null`)) === "#c0c0c0",
      await c.p.eval(`document.querySelector(${JSON.stringify(body)})?.value ?? null`),
    );
    c.step(
      `Body's swatch: ${String(await c.p.eval(`(() => { const w = document.querySelector("[data-look-colours] [data-swatch]"); return w ? getComputedStyle(w).backgroundColor : "no [data-swatch]"; })()`))}`,
    );
    await c.shot("look-colours");

    // and made a picture look again: its front's picture asked, picked from a file
    await menuItem(more("look:1"), "Picture look");
    await up("[data-add-picture-look]");
    s = await now();
    c.check("Make it a picture look: its picture asked", /^Make Silver a picture look$/.test(s.dialog ?? ""), s.dialog);
    await pick('[data-add-picture-look] input[type="file"]');
    await c.shot("picture-asked");
    await button('[role="dialog"] button', "Make it a picture look");
    await shut();
    c.check(
      "Silver a picture look of one view",
      /^Silver, a picture look, 1 view/.test((await looks())[1] ?? ""),
      await looks(),
    );

    // a view added to Silver from its ⋯, its picture picked
    await menuItem(more("look:1"), "Add view");
    await up("[data-add-view]");
    await pick('[data-add-view] input[type="file"]');
    s = await now();
    c.step(`Add view: ${JSON.stringify(s.dialog)}`);
    await c.shot("view-adding");
    await button('[role="dialog"] button', "Add view");
    await shut();
    c.check("Add view: Silver has two views", (await views(1)).length === 2, await views(1));

    // a view duplicated as another side
    await menuItem(more("view:1/0"), "Duplicate as another side");
    await up("[data-duplicate-view]");
    await c.shot("view-duplicating");
    await button('[role="dialog"] button', "Duplicate");
    await shut();
    c.check("Duplicate as another side: Silver has three views", (await views(1)).length === 3, await views(1));

    // outlines copied into Grey's Back (it places none) from its Front: Grey shown (its views' rows open)
    await menuItem(more("look:0"), "Show on the canvas");
    await menuItem(more("view:0/1"), "Copy outlines from");
    await up("[data-copy-outlines]");
    // from Grey's Front (the views Silver gained place nothing)
    const from = await c.p.eval(`(() => {
      const sel = document.querySelector("[data-copy-outlines] select");
      if (!sel) return null;
      const o = [...sel.options].find((x) => /Grey\\b.*Front/.test(x.textContent)) ?? sel.options[0];
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(sel, o.value);
      sel.dispatchEvent(new Event("change", { bubbles: true }));
      return [...sel.options].map((x) => (x === o ? "[" + x.textContent + "]" : x.textContent)).join(" / ");
    })()`);
    c.step(`Copy outlines from: ${String(from)}`);
    await sleep(200);
    await c.shot("outlines-copying");
    await button('[role="dialog"] button', "Copy");
    await shut();
    const back = (await views(0)).find((w) => /^Back,/.test(w ?? "")) ?? "";
    c.check("Copy outlines: Grey's Back places keys", /^Back, [1-9]\d* keys?/.test(back), back);

    // Grey's Back taken out: asked first now that it places keys
    await menuItem(more("view:0/1"), "Delete view");
    await up("[data-ask-first]");
    s = await now();
    c.check("Delete view: asked first", /^Delete Grey's Back\?$/.test(s.dialog ?? ""), s.dialog);
    await button("[data-ask-first]", "Delete view");
    await shut();
    c.check("Grey has three views", (await views(0)).length === 3, await views(0));

    // a key renamed from its row: another of its list's names the view leaves out
    await showView(c.p, "Front", c.kind);
    await menuItem('[data-skin-checklist] button[aria-label="More for 1"]', "Rename");
    await up("[data-rename-shape]");
    const name = await c.p.eval(`document.querySelector("[data-rename-shape] select")?.value ?? null`);
    await c.shot("shape-renaming");
    await button('[role="dialog"] button', "Rename");
    await shut();
    s = await now();
    const rows = JSON.parse(
      await c.p.eval(
        `JSON.stringify([...document.querySelectorAll('[data-skin-checklist] [role="treeitem"]')].map((e) => e.getAttribute("aria-label")))`,
      ),
    );
    c.check(
      `Rename: key 1 called ${String(name)}, 1 not placed`,
      rows.includes(`${String(name)}, placed`) && rows.includes("1, not placed"),
      rows.filter((w) => /^(1|volup|voldown),/.test(w)),
    );

    // Silver taken out: asked first
    await menuItem(more("look:1"), "Delete look");
    await up("[data-ask-first]");
    s = await now();
    c.check("Delete look: asked first", /^Delete Silver\?$/.test(s.dialog ?? ""), s.dialog);
    await c.shot("look-delete-asked");
    await button("[data-ask-first]", "Delete look");
    await shut();
    c.check("one look again", (await looks()).length === 1, await looks());

    // the package's ⋯'s looks: like Grey, generic
    await menuItem(more("package"), "Like Grey");
    c.check("Add a look like Grey: two looks", (await looks()).length === 2, await looks());
    await menuItem(more("package"), "Generic look");
    c.check(
      "Add a generic look: three looks, the last generic",
      (await looks()).length === 3 && /a generic look/.test((await looks())[2] ?? ""),
      await looks(),
    );
    await c.shot("looks-added");

    // every change undone by Undo: the package as it was
    const steps = [];
    for (;;) {
      const step = await c.p.eval(
        `document.querySelector('button[aria-label="Undo"]')?.getAttribute("data-step") ?? ""`,
      );
      if (step === "" || steps.length >= 60) break;
      steps.push(step);
      await pressOn(c.p, UI.undo, "", c.kind);
      await sleep(150);
    }
    c.step(`undone, step by step: ${JSON.stringify(steps)}`);
    const after = await rowsNow();
    c.check(
      `Undo, ${String(steps.length)} times: the package as it was`,
      steps.length < 60 && JSON.stringify(after) === JSON.stringify(was),
      after,
    );
    const props = (await now()).properties ?? "";
    c.check("all undone: the properties show the view shown (not left blank)", /Side=/.test(props), props);
    await c.shot("all-undone");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

/** The scenes by name, each `(p, host, env)` → its record. */
export const EDITOR_SCENES = {
  "skin-editor-pen-polygon": penPolygon,
  "skin-editor-pen-smooth": penSmooth,
  "skin-editor-pen-toggle": penToggle,
  "skin-editor-point-drag": pointDrag,
  "skin-editor-handle-drag": handleDrag,
  "skin-editor-side-bend": sideBend,
  "skin-editor-side-beside-round": sideBesideRound,
  "skin-editor-radius": radius,
  "skin-editor-delete": deletePoint,
  "skin-editor-mirror-mode": mirrorMode,
  "skin-editor-mirror-delete": mirrorDelete,
  "skin-editor-undo-all": undoAll,
  "skin-editor-select": select,
  "skin-editor-place-chain": placeChain,
  "skin-editor-place-chip": placeChip,
  "skin-editor-snapping": snapping,
  "skin-editor-nudges": nudges,
  "skin-editor-zoom": zoom,
  "skin-editor-touch": touch,
  "skin-editor-save-reopen": saveReopen,
  "skin-editor-import-svg": importSvg,
  "skin-editor-export-svg": exportSvg,
  "skin-editor-structure": structure,
  "skin-poses": poses,
  "skin-svg": svgSkin,
  "skin-structure-select": structureSelect,
  "skin-structure-keys": structureKeys,
  "skin-structure-lists": structureLists,
  "skin-structure-menus": structureMenus,
  "skin-structure-panels": structurePanels,
  "skin-structure-changes": structureChanges,
  "skin-editor-marks": marks,
  "skin-editor-frames": smoothToDraw,
};

/** The scenes a page of the demo core serves (the rest are the built-in package's, on a build's page), each with the
 *  library state its page asks for (`?core=demo&skins=…`). */
export const DEMO_SCENES = new Map([
  ["skin-editor-structure", { skins: "curves" }],
  ["skin-poses", { skins: "poses" }],
  ["skin-svg", { skins: "svg" }],
  ["skin-structure-select", { skins: "curves" }],
  ["skin-structure-keys", { skins: "curves" }],
  ["skin-structure-lists", { skins: "curves" }],
  ["skin-structure-menus", { skins: "curves" }],
  ["skin-structure-panels", { skins: "curves" }],
  ["skin-structure-changes", { skins: "curves" }],
]);

/** The scene that runs under a finger, on a tablet's window. */
export const TOUCH_SCENES = new Set(["skin-editor-touch"]);

/** The scene's frames' check, for a caller that records its own (`frameTimes`). */
export { frameTimes };
