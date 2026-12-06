// SPDX-License-Identifier: MPL-2.0
// The canvas over a session of the tests' package: its presses, hover and cursor; snapping's guides and menu; the
// wheel's pan; the view held still through a drag; a held key shaded on its outline. Its marks, drawn from the editing
// model's one list (`model/skin-edit/marks.ts`); a point dragged with the points tool as one step, said and undone; a
// Delete said by its step; the mirror's axis, partner and answering point; what each tool shows; and a product code kept
// whole in the findings' drawer.

import { act, cleanup, createEvent, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Skin5Point, SkinPackage } from "@ngfxe/core";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";

import { outlineOf, placedShape, viewAt, withOutline, type ShapeRef } from "../../model/skin-edit/document";
import { undoable } from "../../model/skin-edit/history";
import { marksOf } from "../../model/skin-edit/marks";
import { freeze, onTestsClock, stamped } from "../../test/clock";
import { renderIn, started } from "../../test/harness";
import { resized, watchResizes } from "../../test/resize";
import { testPackage } from "../../test/skinDoc";
import { Canvas } from "./Canvas";
import { latchesOf } from "./latches";
import { chipWords } from "./MirrorMarks";
import { askCanvas } from "./rowAsks";
import { FINGER_LIFT_PX } from "./RadiusReadout";
import { createSession, docNow, SessionContext } from "./session";
import { fitView, toPicture, toScreen, transformOf, type Pair } from "./viewport";

/** The size the canvas is drawn at in a document that lays nothing out (`Canvas.tsx`'s). */
const NOMINAL: Pair = [960, 640];

// a test that freezes the tests' clock runs the page's timers on it, never the host's speed (`../../test/clock.ts`)
onTestsClock();

const PKG: SkinPackage = {
  id: "test-fold",
  title: "A test fold",
  built_in: false,
  skins: [],
  fits: ["TF-1"],
  findings: [],
  files: [],
  front: null,
};

/** The test package's front's fit at the nominal size: a picture's point on the screen, as a pointer's event takes it. */
function screenAt(p: Pair): { clientX: number; clientY: number } {
  const [clientX, clientY] = toScreen(fitView([10, 20, 580, 960], NOMINAL), p, NOMINAL);
  return { clientX, clientY };
}

/** The canvas over `session`, its application region. */
async function canvasOf(session: ReturnType<typeof createSession>): Promise<HTMLElement> {
  const h = await started();
  renderIn(
    h,
    <TooltipProvider>
      <SessionContext value={session}>
        <Canvas />
      </SessionContext>
    </TooltipProvider>,
  );
  return screen.getByRole("application", { name: "Open · Front of A test fold" });
}

const FRONT = { look: 0, view: 0 } as const;
const KEY_1 = { ...FRONT, kind: "key", index: 0 } as const;
const KEY_2 = { ...FRONT, kind: "key", index: 1 } as const;
const POWER = { ...FRONT, kind: "key", index: 3 } as const;

/** Key 1's ring as the tests' package has it. */
const KEY_1_RING: Skin5Point[] = [
  [100, 600],
  [180, 600],
  [180, 650],
  [100, 650],
];

/** A session of the tests' package, mirror mode off unless `mirror`. */
function sessionOf(mirror = false) {
  const s = createSession(PKG, testPackage(), {});
  s.getState().setMirror(mirror);
  return s;
}

/** The session's document with `ref` given the ring `ring`, as a step. */
function reshaped(session: ReturnType<typeof createSession>, ref: ShapeRef, ring: Skin5Point[]): void {
  session.getState().change(withOutline(docNow(session.getState()), ref, { kind: "ring", ring }), { label: "Reshape" });
}

describe("the canvas's presses", () => {
  it("a primary press starts no text selection and focuses the canvas; a finger's drag starts no fling", async () => {
    const canvas = await canvasOf(sessionOf());
    expect(canvas).toHaveClass("select-none");
    const down = createEvent.pointerDown(canvas, { ...screenAt([300, 300]), pointerId: 1, button: 0, buttons: 1 });
    fireEvent(canvas, down);
    expect(down.defaultPrevented).toBe(true);
    expect(canvas).toHaveFocus();
    stamped.pointerUp(canvas, { ...screenAt([300, 300]), pointerId: 1, button: 0, buttons: 0 });
    const move = createEvent.touchMove(canvas, { cancelable: true });
    fireEvent(canvas, move);
    expect(move.defaultPrevented).toBe(true);
  });

  it("a lost capture ends the drag: what it moved put back, no step, and later moves move nothing", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const start = screenAt([140, 625]);
    const outline = () => outlineOf(docNow(session.getState()), KEY_1);
    stamped.pointerDown(canvas, { ...start, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerMove(canvas, { ...start, clientX: start.clientX + 20, pointerId: 1, buttons: 1 });
    expect(outline()).not.toEqual({ kind: "ring", ring: KEY_1_RING });
    fireEvent.lostPointerCapture(canvas, { pointerId: 1 });
    expect(outline()).toEqual({ kind: "ring", ring: KEY_1_RING });
    expect(undoable(session.getState().history)).toBeUndefined();
    stamped.pointerMove(canvas, { ...start, clientX: start.clientX + 40, pointerId: 1, buttons: 1 });
    expect(outline()).toEqual({ kind: "ring", ring: KEY_1_RING });
  });

  it("a double click counted by the canvas takes the shape's points when detail is 0", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const at = screenAt([140, 625]);
    for (let i = 0; i < 2; i++) {
      stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 0 });
      stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 0 });
    }
    expect(session.getState().tool).toBe("points");
    expect(session.getState().selection.shapes).toEqual([KEY_1]);
  });

  it("counts a press soon after a drag as a first press: a drag and a click are no double click", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const at = screenAt([140, 625]);
    const out = { ...at, clientX: at.clientX + 20 };
    // key 1 dragged out and back where it was, then pressed again at once on the same spot
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 0 });
    stamped.pointerMove(canvas, { ...out, pointerId: 1, buttons: 1 });
    stamped.pointerMove(canvas, { ...at, pointerId: 1, buttons: 1 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 0 });
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 0 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 0 });
    expect(session.getState().tool).toBe("select");
    // a click then: the second press of two clicks is a double click still
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 0 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 0 });
    expect(session.getState().tool).toBe("points");
  });

  it("counts a double click on one shape alone: a click on key 1 then on key 2 beside it selects key 2", async () => {
    const session = sessionOf();
    // key 2 moved up against key 1's right side, 2 px from it
    reshaped(session, KEY_2, [
      [182, 600],
      [260, 600],
      [260, 650],
      [182, 650],
    ]);
    const canvas = await canvasOf(session);
    for (const p of [
      [178, 625],
      [184, 625],
    ] as const) {
      const at = screenAt(p);
      stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 0 });
      stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 0 });
    }
    expect(session.getState().tool).toBe("select");
    expect(session.getState().selection.shapes).toEqual([KEY_2]);
  });

  it("under a finger, a tap on a corner then on its ◎ is no double tap; two taps on the ◎ are, and make it sharp", async () => {
    const session = sessionOf();
    reshaped(session, KEY_1, [
      [100, 600, 8],
      [180, 600],
      [180, 650],
      [100, 650],
    ]);
    session.getState().setTool("points");
    session.getState().select({ shapes: [KEY_1], nodes: [{ shape: KEY_1, handle: { kind: "point", i: 0 } }] });
    const canvas = await canvasOf(session);
    const v = fitView([10, 20, 580, 960], NOMINAL);
    const o = outlineOf(docNow(session.getState()), KEY_1);
    // a finger's marks from its first tap on: the dot a finger's distance from its corner
    const marks =
      o === undefined ? [] : marksOf(o, { zoom: v.zoom, selected: [{ kind: "point", i: 0 }], finger: true });
    const corner = marks.find((m) => m.handle.kind === "point" && m.handle.i === 0);
    const dot = marks.find((m) => m.glyph === "radius");
    if (corner === undefined || dot === undefined) throw new Error("no corner or radius dot");
    const tap = (at: Pair) => {
      const [clientX, clientY] = toScreen(v, at, NOMINAL);
      const finger = { pointerId: 9, pointerType: "touch", clientX, clientY, button: 0 };
      stamped.pointerDown(canvas, { ...finger, buttons: 1, detail: 0 });
      stamped.pointerUp(canvas, { ...finger, buttons: 0, detail: 0 });
    };
    const r = () => {
      const ring = outlineOf(docNow(session.getState()), KEY_1);
      return ring?.kind === "ring" ? ring.ring[0] : undefined;
    };
    tap(corner.at);
    tap(dot.at);
    expect(r()).toEqual([100, 600, 8]);
    tap(dot.at);
    expect(r()).toEqual([100, 600]);
  });

  it("leaves a locked list's shapes alone: a click on key 1 with the keys locked takes nothing and says why", async () => {
    const session = sessionOf();
    session.getState().lockLayer("keys", true);
    const canvas = await canvasOf(session);
    const at = screenAt([140, 625]);
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 1 });
    expect(session.getState().selection.shapes).toEqual([]);
    expect(document.querySelector("[data-skin-canvas] [aria-live]")?.textContent).toBe(
      "Keys are locked: unlock them in Structure to edit them",
    );
    // let go, the same click takes it; a lock keeps what the structure selected
    act(() => {
      session.getState().lockLayer("keys", false);
    });
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 1 });
    expect(session.getState().selection.shapes).toEqual([KEY_1]);
    act(() => {
      session.getState().lockLayer("keys", true);
    });
    expect(session.getState().selection.shapes).toEqual([KEY_1]);
  });

  it("brings a row's shapes into sight where they are out of it, at the zoom they are seen at", async () => {
    const session = sessionOf();
    await canvasOf(session);
    // 2:1 about the top of the picture: key 1 (100..180, 600..650) far below the canvas
    act(() => {
      session.getState().setCanvas({ fit: false, zoom: 2, centre: [300, 100] });
    });
    act(() => {
      askCanvas(session, "show", [KEY_1]);
    });
    const v = session.getState().canvas;
    expect(v?.zoom).toBe(2);
    const [x0, y0] = toScreen(v ?? { fit: false, zoom: 2, centre: [0, 0] }, [100, 600], NOMINAL);
    const [x1, y1] = toScreen(v ?? { fit: false, zoom: 2, centre: [0, 0] }, [180, 650], NOMINAL);
    expect([x0 >= 0, y0 >= 0, x1 <= NOMINAL[0], y1 <= NOMINAL[1]]).toEqual([true, true, true, true]);
    // in sight already: the view left as it is
    const was = session.getState().canvas;
    act(() => {
      askCanvas(session, "show", [KEY_1]);
    });
    expect(session.getState().canvas).toBe(was);
  });

  it("asks the scale's millimetres only once the second press is let go, the tap's own click not the dialog's", async () => {
    const session = sessionOf();
    session.getState().setTool("scale");
    const canvas = await canvasOf(session);
    const [a, b] = [screenAt([100, 200]), screenAt([100, 400])];
    const finger = { pointerId: 3, pointerType: "touch", button: 0 };
    fireEvent.pointerDown(canvas, { ...a, ...finger, buttons: 1, detail: 1 });
    fireEvent.pointerUp(canvas, { ...a, ...finger, buttons: 0, detail: 1 });
    fireEvent.pointerDown(canvas, { ...b, ...finger, buttons: 1, detail: 1 });
    // the second point held: nothing asked yet
    expect(screen.queryByRole("dialog", { name: "The view's scale" })).toBeNull();
    fireEvent.pointerUp(canvas, { ...b, ...finger, buttons: 0, detail: 1 });
    const ask = await screen.findByRole("dialog", { name: "The view's scale" });
    // the tap's own click, landing on Cancel under the finger as the dialog opens: not the dialog's
    const cancel = within(ask).getByRole("button", { name: "Cancel" });
    fireEvent.click(cancel);
    expect(screen.getByRole("dialog", { name: "The view's scale" })).toBeInTheDocument();
    // a press of its own on Cancel: it closes the dialog
    fireEvent.pointerDown(cancel);
    fireEvent.click(cancel);
    expect(screen.queryByRole("dialog", { name: "The view's scale" })).toBeNull();
  });

  it("hover and click name the same shape", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    // the power key on the move strip across the top: the key, the smaller, for both
    const at = screenAt([310, 26]);
    stamped.pointerMove(canvas, { ...at, pointerId: 1, buttons: 0 });
    expect(canvas.querySelector("[data-preview]")).toHaveAttribute("data-preview-of", "key:3");
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 1 });
    expect(session.getState().selection.shapes).toEqual([POWER]);
    // the display's light over the screen it lights: of two alike, the topmost drawn
    stamped.pointerMove(canvas, { ...screenAt([300, 200]), pointerId: 1, buttons: 0 });
    expect(canvas.querySelector("[data-preview]")).toHaveAttribute("data-preview-of", "light:1");
  });

  it("after a press, the cursor over empty canvas is the default", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const at = screenAt([140, 625]);
    stamped.pointerMove(canvas, { ...at, pointerId: 1, buttons: 0 });
    expect(canvas.style.cursor).toBe("move");
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerUp(canvas, { ...at, pointerId: 1, button: 0, buttons: 0, detail: 1 });
    stamped.pointerMove(canvas, { ...screenAt([50, 900]), pointerId: 1, buttons: 0 });
    expect(["", "default"]).toContain(canvas.style.cursor);
    // and a click moved nothing: no step, key 1 not set by hand
    expect(undoable(session.getState().history)).toBeUndefined();
    expect(viewAt(docNow(session.getState()), FRONT)?.keys?.[0]).not.toHaveProperty("pinned");
  });

  it("sets a key moved by hand by hand in the same step, says so, and Undo takes both back", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const start = screenAt([140, 625]);
    stamped.pointerDown(canvas, { ...start, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerMove(canvas, { ...start, clientX: start.clientX + 20, pointerId: 1, buttons: 1 });
    stamped.pointerUp(canvas, { ...start, clientX: start.clientX + 20, pointerId: 1, button: 0, buttons: 0 });
    const key1 = () => viewAt(docNow(session.getState()), FRONT)?.keys?.[0];
    expect(key1()?.pinned).toBe(true);
    expect(document.querySelector('[aria-live="polite"]')?.textContent ?? "").toMatch(
      /^key 1 moved [\d.]+ pixels? right, set by hand$/,
    );
    expect(session.getState().hint).toBe("Key 1 set by hand: the fit does not move it");
    // one step: undone, the key back where it was and not set by hand
    session.getState().undo();
    expect(key1()).not.toHaveProperty("pinned");
    expect(outlineOf(docNow(session.getState()), KEY_1)).toEqual({ kind: "ring", ring: KEY_1_RING });
  });
});

describe("the canvas's snapping", () => {
  it("a gap guide shows its distance", async () => {
    // a, b and c in a row, 30 apart and then 36: c dragged a little left takes the gap of 30, its guides labelled
    let doc = docNow(sessionOf().getState());
    for (const [name, x] of [
      ["a", 400],
      ["b", 460],
      ["c", 526],
    ] as const) {
      const ring: Skin5Point[] = [
        [x, 800],
        [x + 30, 800],
        [x + 30, 830],
        [x, 830],
      ];
      doc = placedShape(doc, FRONT, { kind: "key", key: name }, { kind: "ring", ring }).doc;
    }
    const session = createSession(PKG, doc.manifest, {});
    session.getState().setMirror(false);
    const canvas = await canvasOf(session);
    const at = screenAt([541, 815]);
    stamped.pointerDown(canvas, { ...at, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerMove(canvas, { ...at, clientX: at.clientX - 4, pointerId: 1, buttons: 1 });
    const labels = [...canvas.querySelectorAll("[data-guide-label]")].map((e) => e.textContent);
    expect(labels).toContain("30 px · 3.2 mm");
    expect(outlineOf(docNow(session.getState()), { ...FRONT, kind: "key", index: 6 })).toEqual({
      kind: "ring",
      ring: [
        [520, 800],
        [550, 800],
        [550, 830],
        [520, 830],
      ],
    });
    stamped.pointerUp(canvas, { ...at, clientX: at.clientX - 4, pointerId: 1, button: 0, buttons: 0 });
    expect(canvas.querySelector("[data-guide-label]")).toBeNull();
  });

  it("switches snapping from its split button: one part on and off, its menu what snaps and how to hold it off", async () => {
    const session = sessionOf();
    await canvasOf(session);
    const user = userEvent.setup();
    const toolbar = screen.getByRole("toolbar", { name: "Snap, mirror and view" });
    expect(within(toolbar).queryByRole("button", { name: "Shapes" })).toBeNull();
    await user.click(within(toolbar).getByRole("button", { name: "What snaps" }));
    const menu = await screen.findByRole("menu");
    expect(menu).toHaveTextContent(/Ctrl/);
    await user.click(within(menu).getByRole("menuitemcheckbox", { name: "Shapes" }));
    expect(session.getState().snapping).toMatchObject({ shapes: false, centre: true });
    await user.keyboard("{Escape}");
    // the switch: on while anything snaps; off, nothing does; on again, both do
    const snap = within(toolbar).getByRole("button", { name: "Snap" });
    expect(snap).toHaveAttribute("aria-pressed", "true");
    await user.click(snap);
    expect(session.getState().snapping).toMatchObject({ shapes: false, centre: false });
    expect(snap).toHaveAttribute("aria-pressed", "false");
    await user.click(snap);
    expect(session.getState().snapping).toMatchObject({ shapes: true, centre: true });
  });
});

describe("the canvas's view and its shading", () => {
  it("pans by a wheel's lines as far as they go on the screen, not a pixel a line", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const fit = fitView([10, 20, 580, 960], NOMINAL);
    // three lines down: 48 screen pixels, the picture moving up under the canvas
    fireEvent.wheel(canvas, { deltaY: 3, deltaMode: 1 });
    const v = session.getState().canvas;
    expect(v?.zoom).toBeCloseTo(fit.zoom, 9);
    expect(v?.centre[1]).toBeCloseTo(fit.centre[1] + 48 / fit.zoom, 6);
  });

  it("zooms to 64:1 about the pointer as the drawing is placed on the screen: the point under it stays put", async () => {
    // the drawing a fraction of a pixel off its box, as a window's scale can place it: its own matrix says where
    const ctm = { a: 1, b: 0, c: 0, d: 1, e: 0.4, f: 0.3 };
    const proto = SVGSVGElement.prototype as unknown as { getScreenCTM?: (() => unknown) | undefined };
    const was = proto.getScreenCTM;
    proto.getScreenCTM = () => ctm;
    try {
      const session = sessionOf();
      const canvas = await canvasOf(session);
      const at: Pair = [301.7, 222.9];
      // the picture's point under `at`, as the drawing's matrix places the canvas's own pixels
      const under = () => {
        const s = session.getState();
        const v = s.canvas ?? fitView([10, 20, 580, 960], NOMINAL);
        return toPicture(v, [at[0] - ctm.e, at[1] - ctm.f], NOMINAL);
      };
      const before = under();
      // the pointer over the canvas at `at`, then + to 64:1 about it (a wheel's Ctrl takes the same way)
      stamped.pointerMove(canvas, { clientX: at[0], clientY: at[1], pointerId: 1, buttons: 0 });
      canvas.focus();
      for (let i = 0; i < 60 && (session.getState().canvas?.zoom ?? 0) < 64; i++)
        stamped.keyDown(canvas, { key: "+", code: "Equal", shiftKey: true });
      const v = session.getState().canvas;
      expect(v?.zoom).toBe(64);
      const after = under();
      expect(Math.hypot(after[0] - before[0], after[1] - before[1]) * 64).toBeLessThan(0.01);
    } finally {
      proto.getScreenCTM = was;
    }
  });

  it("holds still from a press to its release: a room changed mid-drag moves nothing until the release", async () => {
    watchResizes();
    try {
      // key 1 dragged 30 pixels right, the canvas narrowed halfway (a panel shown beside it) or not
      const dragged = async (narrowed: boolean) => {
        const session = sessionOf();
        const canvas = await canvasOf(session);
        const drawn = () => canvas.querySelector('g[id^="skin-canvas-"]')?.getAttribute("transform");
        const start = screenAt([140, 625]);
        const at = (dx: number) => ({ ...start, clientX: start.clientX + dx, pointerId: 1 });
        const before = drawn();
        stamped.pointerDown(canvas, { ...at(0), button: 0, buttons: 1, detail: 1 });
        stamped.pointerMove(canvas, { ...at(10), buttons: 1 });
        const frame = canvas.closest("[data-skin-canvas]");
        if (narrowed && frame !== null) {
          Object.defineProperty(frame, "clientWidth", { configurable: true, value: 480 });
          Object.defineProperty(frame, "clientHeight", { configurable: true, value: 640 });
          resized();
        }
        stamped.pointerMove(canvas, { ...at(30), buttons: 1 });
        const during = drawn();
        stamped.pointerUp(canvas, { ...at(30), button: 0, buttons: 0 });
        const out = { before, during, after: drawn(), ring: outlineOf(docNow(session.getState()), KEY_1) };
        cleanup();
        return out;
      };
      const still = await dragged(false);
      const narrowed = await dragged(true);
      // the view as pressed until the release, and key 1 where the drag let it go
      expect(narrowed.ring).not.toEqual({ kind: "ring", ring: KEY_1_RING });
      expect(narrowed.ring).toEqual(still.ring);
      expect(narrowed.during).toBe(narrowed.before);
      // the narrower canvas taken at the release: the picture fitted to it
      expect(narrowed.after).not.toBe(narrowed.before);
      expect(narrowed.after).toBe(transformOf(fitView([10, 20, 580, 960], [480, 640]), [480, 640]));
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("shades a key pressed on its outline as it is dragged, not where it was pressed", async () => {
    const session = sessionOf();
    const canvas = await canvasOf(session);
    const start = screenAt([140, 625]);
    stamped.pointerDown(canvas, { ...start, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    expect(canvas.querySelector('[data-preview="held"]')).toHaveAttribute(
      "d",
      "M 100 600 L 180 600 L 180 650 L 100 650 Z",
    );
    stamped.pointerMove(canvas, { ...start, clientX: start.clientX + 20, pointerId: 1, buttons: 1 });
    const o = outlineOf(docNow(session.getState()), KEY_1);
    const first = o?.kind === "ring" ? o.ring[0] : undefined;
    const x: number = Array.isArray(first) ? (first[0] as number) : 0;
    expect(x).toBeGreaterThan(100);
    expect(canvas.querySelector('[data-preview="held"]')?.getAttribute("d")).toMatch(
      new RegExp(`^M ${String(x)} 600 `),
    );
    stamped.pointerUp(canvas, { ...start, clientX: start.clientX + 20, pointerId: 1, button: 0, buttons: 0 });
    expect(canvas.querySelector('[data-preview="held"]')).toBeNull();
  });
});

describe("the canvas's marks", () => {
  it("draws a curve's handles orange and its points blue, each cased, solid where selected", async () => {
    const session = sessionOf();
    reshaped(session, POWER, [
      { at: [100, 700], out: [20, -20] },
      { at: [180, 700], in: [-20, -20] },
      [180, 750],
      [100, 750],
    ]);
    session.getState().setTool("points");
    const handle = { shape: POWER, handle: { kind: "out", i: 0 } } as const;
    session.getState().select({ shapes: [POWER], nodes: [handle] });
    const canvas = await canvasOf(session);
    const classOf = (sel: string) => canvas.querySelector(sel)?.getAttribute("class") ?? "";
    const has = (sel: string, c: string) => classOf(sel).split(" ").includes(c);
    // the handles: the control colour, the selected one filled with it, the other hollow; their lines too
    expect(has('[data-handle="out:0"]', "fill-edit-control")).toBe(true);
    expect(has('[data-handle="in:1"]', "stroke-edit-control")).toBe(true);
    expect(has('[data-handle="in:1"]', "fill-edit-rim-light")).toBe(true);
    expect(has('[data-handle-line="in:1"]', "stroke-edit-control")).toBe(true);
    expect(canvas.querySelector('[data-handle="in:1"]')).toHaveAttribute("data-mark", "handle");
    // the points: the points' blue, a corner a square
    expect(has('[data-handle="point:2"]', "stroke-edit-point")).toBe(true);
    expect(classOf('[data-handle="point:2"]')).not.toMatch(/control/);
    expect(canvas.querySelector('[data-handle="point:2"]')?.tagName.toLowerCase()).toBe("rect");
    // each mark over its two rims, each line over its dark under-stroke: none of them takes a press
    for (const el of canvas.querySelectorAll("[data-handle]")) {
      const light = el.previousElementSibling?.previousElementSibling;
      expect(el.previousElementSibling?.getAttribute("class")).toContain("fill-edit-rim-dark");
      expect(light?.getAttribute("class")).toContain("fill-edit-rim-light");
      expect(el.previousElementSibling).toHaveAttribute("pointer-events", "none");
    }
    for (const el of canvas.querySelectorAll("[data-handle-line], [data-shape], [data-selected]")) {
      expect(el.previousElementSibling?.getAttribute("class")).toContain("stroke-edit-rim-dark");
      expect(el.previousElementSibling).toHaveAttribute("data-casing");
    }
  });

  it("draws handles for the selected points and their neighbours only, and every point by its kind", async () => {
    // ten smooth points along y 700, then two corners: point 4 selected, its handles and its neighbours' drawn
    const ring: Skin5Point[] = [];
    for (let i = 0; i < 10; i++) ring.push({ at: [100 + 30 * i, 700], in: [-10, 0], out: [10, 0], smooth: true });
    ring.push([370, 760], [100, 760]);
    const session = sessionOf();
    reshaped(session, POWER, ring);
    session.getState().setTool("points");
    session.getState().select({ shapes: [POWER], nodes: [{ shape: POWER, handle: { kind: "point", i: 4 } }] });
    const canvas = await canvasOf(session);
    const handles = [...canvas.querySelectorAll('[data-handles="key:3"] [data-kind="handle"]')].map((e) =>
      e.getAttribute("data-handle"),
    );
    expect(handles.sort()).toEqual(["in:3", "in:4", "in:5", "out:3", "out:4", "out:5"]);
    expect(canvas.querySelectorAll('[data-handles="key:3"] [data-handle^="point:"]')).toHaveLength(12);
    expect(canvas.querySelector('[data-handle="point:4"]')).toHaveAttribute("data-kind", "smooth");
    expect(canvas.querySelector('[data-handle="point:10"]')).toHaveAttribute("data-kind", "corner");
  });

  it("draws a rounded corner's mark on its arc, and its radius dot once it is selected", async () => {
    const session = sessionOf();
    reshaped(session, POWER, [
      [100, 700, 8],
      [200, 700, 8],
      [200, 760, 8],
      [100, 760, 8],
    ]);
    session.getState().setTool("points");
    session.getState().select({ shapes: [POWER], nodes: [{ shape: POWER, handle: { kind: "point", i: 1 } }] });
    const canvas = await canvasOf(session);
    const ids = [...canvas.querySelectorAll('[data-handles="key:3"] [data-handle]')].map((e) =>
      e.getAttribute("data-handle"),
    );
    expect(ids.filter((i) => i?.startsWith("point:") === true)).toEqual(["point:0", "point:1", "point:2", "point:3"]);
    expect(canvas.querySelector('[data-handle="point:1"]')).toHaveAttribute("data-kind", "rounded");
    expect(ids.filter((i) => i?.startsWith("radius:") === true)).toEqual(["radius:1"]);
  });
});

describe("what a tool shows on the canvas", () => {
  it("draws Select's transform handles round the selection: eight squares, and the turn knob on its line", async () => {
    const session = sessionOf();
    session.getState().select({ shapes: [KEY_1], nodes: [] });
    const canvas = await canvasOf(session);
    const ids = [...canvas.querySelectorAll("[data-transform]")].map((e) => e.getAttribute("data-transform"));
    expect(ids.sort()).toEqual(["e", "n", "ne", "nw", "s", "se", "sw", "turn", "w"]);
    expect(canvas.querySelector('[data-transform="nw"]')).toHaveAttribute("data-mark", "box");
    expect(canvas.querySelector('[data-transform="turn"]')).toHaveAttribute("data-mark", "turn");
    expect(canvas.querySelector("[data-transform-line]")?.previousElementSibling).toHaveAttribute("data-casing");
    // the points tool takes the points, not the box
    act(() => {
      session.getState().setTool("points");
    });
    expect(canvas.querySelector("[data-transform]")).toBeNull();
  });

  it("rings Reshape's reach round the spot it would pull: the guides' magenta, solid, cased", async () => {
    const session = sessionOf();
    session.getState().select({ shapes: [KEY_1], nodes: [] });
    session.getState().setTool("reshape");
    const canvas = await canvasOf(session);
    stamped.pointerMove(canvas, { ...screenAt([140, 601]), pointerId: 1, buttons: 0 });
    const ring = canvas.querySelector("[data-reach-ring]");
    expect(ring?.getAttribute("class")).toContain("stroke-edit-guide");
    expect(ring).not.toHaveAttribute("stroke-dasharray");
    expect(ring?.previousElementSibling).toHaveAttribute("data-casing");
  });

  it("says the radius beside its dot while it is dragged, in words over the canvas, gone once let go", async () => {
    const session = sessionOf();
    reshaped(session, POWER, [
      [100, 700, 8],
      [200, 700, 8],
      [200, 760, 8],
      [100, 760, 8],
    ]);
    session.getState().setTool("points");
    session.getState().select({ shapes: [POWER], nodes: [{ shape: POWER, handle: { kind: "point", i: 1 } }] });
    const canvas = await canvasOf(session);
    const v = fitView([10, 20, 580, 960], NOMINAL);
    const o = outlineOf(docNow(session.getState()), POWER);
    const dot =
      o === undefined
        ? undefined
        : marksOf(o, { zoom: v.zoom, selected: [{ kind: "point", i: 1 }] }).find((m) => m.glyph === "radius");
    if (dot === undefined) throw new Error("no radius dot");
    const [x, y] = toScreen(v, dot.at, NOMINAL);
    stamped.pointerDown(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, buttons: 1, detail: 1 });
    stamped.pointerMove(canvas, { clientX: x + 6, clientY: y + 6, pointerId: 1, buttons: 1 });
    const readout = document.querySelector("[data-radius-readout]");
    // the radius as the file holds it, to hundredths
    expect(readout?.textContent).toMatch(/^\d+(\.\d{1,2})? px$/);
    expect(readout?.closest("svg")).toBeNull();
    stamped.pointerUp(canvas, { clientX: x + 6, clientY: y + 6, pointerId: 1, button: 0 });
    expect(document.querySelector("[data-radius-readout]")).toBeNull();
  });

  it("says the radius under a finger once its press strays past a finger's threshold, raised clear of the fingertip", async () => {
    const session = sessionOf();
    reshaped(session, POWER, [
      [100, 700, 8],
      [200, 700, 8],
      [200, 760, 8],
      [100, 760, 8],
    ]);
    session.getState().setTool("points");
    session.getState().select({ shapes: [POWER], nodes: [{ shape: POWER, handle: { kind: "point", i: 1 } }] });
    const canvas = await canvasOf(session);
    // the loupe shows under a finger still for 150 ms (`./pixels.ts`), which a loaded host's frame can outlast: its
    // timer on the tests' clock, the frame the host's
    freeze();
    const v = fitView([10, 20, 580, 960], NOMINAL);
    const o = outlineOf(docNow(session.getState()), POWER);
    const dot =
      o === undefined
        ? undefined
        : marksOf(o, { zoom: v.zoom, selected: [{ kind: "point", i: 1 }] }).find((m) => m.glyph === "radius");
    if (dot === undefined) throw new Error("no radius dot");
    const [x, y] = toScreen(v, dot.at, NOMINAL);
    const finger = { pointerId: 7, pointerType: "touch" };
    stamped.pointerDown(canvas, { ...finger, clientX: x, clientY: y, button: 0, buttons: 1, detail: 1 });
    // within a finger's 8 px the press is a press: nothing dragged, nothing to read
    stamped.pointerMove(canvas, { ...finger, clientX: x + 3, clientY: y + 3, buttons: 1 });
    expect(document.querySelector("[data-radius-readout]")).toBeNull();
    // the frame over (a move is taken at once, then the rest of its frame's at the next)
    await act(async () => {
      await new Promise((done) => requestAnimationFrame(done));
    });
    // past it, along the corner's bisector (in and down-left): the radius said, a fingertip's height above the dot
    stamped.pointerMove(canvas, { ...finger, clientX: x - 9, clientY: y + 9, buttons: 1 });
    const readout = document.querySelector<HTMLElement>("[data-radius-readout]");
    expect(readout?.textContent).toMatch(/^\d+(\.\d{1,2})? px$/);
    const r = outlineOf(docNow(session.getState()), POWER);
    const now = r === undefined ? undefined : marksOf(r, { zoom: v.zoom, selected: [{ kind: "point", i: 1 }] });
    const moved = now?.find((m) => m.glyph === "radius");
    if (moved === undefined) throw new Error("no radius dot after the drag");
    expect(parseFloat(readout?.style.top ?? "NaN")).toBeCloseTo(toScreen(v, moved.at, NOMINAL)[1] - FINGER_LIFT_PX, 3);
    stamped.pointerUp(canvas, { ...finger, clientX: x - 9, clientY: y + 9, button: 0 });
    expect(document.querySelector("[data-radius-readout]")).toBeNull();
  });
});

describe("the canvas's edits", () => {
  it("drags a point with the points tool: one step, said, undone", async () => {
    const session = sessionOf();
    session.getState().select({ shapes: [POWER], nodes: [] });
    session.getState().setTool("points");
    const canvas = await canvasOf(session);
    // its first point, (280, 20), dragged 12 screen pixels left at the fit's zoom
    const [x, y] = toScreen(fitView([10, 20, 580, 960], NOMINAL), [280, 20], NOMINAL);
    stamped.pointerDown(canvas, { clientX: x, clientY: y, pointerId: 1, button: 0, detail: 1 });
    stamped.pointerMove(canvas, { clientX: x - 12, clientY: y, pointerId: 1, buttons: 1 });
    stamped.pointerUp(canvas, { clientX: x - 12, clientY: y, pointerId: 1, button: 0 });
    const first = () => {
      const o = outlineOf(docNow(session.getState()), POWER);
      return o?.kind === "ring" ? o.ring[0] : undefined;
    };
    const moved = first();
    expect(Array.isArray(moved) ? (moved[0] as number) : 0).toBeLessThan(280);
    expect(undoable(session.getState().history)?.label).toMatch(/move a point of /);
    // one step
    session.getState().undo();
    expect(first()).toEqual([280, 20]);
  });

  it("says a Delete by its step: key 1 taken out, never reshaped nor the next key moved", async () => {
    const session = sessionOf();
    session.getState().select({ shapes: [KEY_1], nodes: [] });
    const canvas = await canvasOf(session);
    canvas.focus();
    stamped.keyDown(canvas, { key: "Delete", code: "Delete" });
    expect(docNow(session.getState()).manifest.looks[0]?.kind === "picture").toBe(true);
    expect(outlineOf(docNow(session.getState()), KEY_1)?.kind).toBe("ring");
    expect(screen.getByText("delete key 1")).toBeInTheDocument();
    expect(screen.queryByText(/ (reshaped|moved)\b/)).toBeNull();
  });
});

describe("the canvas's mirror", () => {
  it("the axis and the partner are drawn while mirror mode is on", async () => {
    // keys 1 and 3 mirror each other about the upright line through x 300
    const session = sessionOf(true);
    session.getState().select({ shapes: [KEY_1], nodes: [] });
    const canvas = await canvasOf(session);
    const axis = canvas.querySelector("[data-axis]");
    expect(Number(axis?.getAttribute("x1"))).toBeCloseTo(300, 6);
    expect(Number(axis?.getAttribute("x2"))).toBeCloseTo(300, 6);
    expect(canvas.querySelector("[data-axis-knob]")).not.toBeNull();
    expect(canvas.querySelector("[data-axis-chip]")?.textContent).toMatch(/^Axis · /);
    // key 1's partner, key 3: drawn dashed, marked ⇋
    const partner = canvas.querySelector('[data-mirror-of="key:2"]');
    expect(partner?.getAttribute("data-mirror-mark")).toBe("⇋");
    expect(partner?.querySelector("[data-partner]")).not.toBeNull();
    // mirror mode off: none of it
    act(() => {
      session.getState().setMirror(false);
    });
    expect(canvas.querySelector("[data-mirror]")).toBeNull();
  });

  it("says the axis's tilt rounded before its sign, and marks a pair as a chip over the canvas", async () => {
    expect(chipWords("the keypad's plane from 6 pairs", false, false, -0.001)).toBe(
      "Axis · the keypad's plane · 0.00°",
    );
    expect(chipWords("", true, true, 1.234)).toBe("Axis · set by hand · +1.23° · locked");
    expect(chipWords("", true, false, -0.5)).toBe("Axis · set by hand · -0.50°");
    // how it was found in its first words: the whole of it is the mirror's panel's
    expect(chipWords("the line axis alone (no plane: fewer than two pairs), from 1 pair(s)", false, false, 0)).toBe(
      "Axis · the line axis alone · 0.00°",
    );
    expect(chipWords("upright through the frame's middle", false, false, 0)).toBe(
      "Axis · upright through the frame's middle · 0.00°",
    );
    const session = sessionOf(true);
    session.getState().select({ shapes: [KEY_1], nodes: [] });
    const canvas = await canvasOf(session);
    const chip = canvas.querySelector<HTMLElement>('[data-mirror-chip="⇋"]');
    expect(chip?.getAttribute("data-mirror-chip-of")).toBe("key:2");
    expect(chip?.className).toMatch(/(^| )border-mirror-border( |$)/);
    expect(chip?.closest("svg")).toBeNull();
  });

  it("a selected point's answering point is drawn as a × on its partner, at its mark", async () => {
    // keys 1 and 3 boxes with corners rounded by 8 px, mirror images of each other about x 300
    const session = sessionOf(true);
    reshaped(session, KEY_1, [
      [100, 600, 8],
      [180, 600, 8],
      [180, 650, 8],
      [100, 650, 8],
    ]);
    reshaped(session, { ...FRONT, kind: "key", index: 2 }, [
      [500, 600, 8],
      [420, 600, 8],
      [420, 650, 8],
      [500, 650, 8],
    ]);
    session.getState().setTool("points");
    session.getState().select({ shapes: [KEY_1], nodes: [{ shape: KEY_1, handle: { kind: "point", i: 1 } }] });
    const canvas = await canvasOf(session);
    const images = [...canvas.querySelectorAll("[data-mirror-image]")];
    expect(images).toHaveLength(1);
    // its middle on the arc of key 3's top left corner, in the mirror's teal
    const n = (images[0]?.getAttribute("d") ?? "").match(/-?[\d.]+/g)?.map(Number) ?? [];
    const inset = 8 - 8 / Math.SQRT2;
    expect(((n[0] ?? 0) + (n[2] ?? 0)) / 2).toBeCloseTo(420 + inset, 2);
    expect(((n[1] ?? 0) + (n[3] ?? 0)) / 2).toBeCloseTo(600 + inset, 2);
    expect(images[0]?.getAttribute("class")).toContain("stroke-edit-mirror");
  });

  it("takes the touch latches as the keys they stand for: Constrain as Shift held, No snap as Ctrl held", async () => {
    // the same drag of key 1, once with a key held and once with its latch on: the same document
    const drag = async (key: "shiftKey" | "ctrlKey", held: boolean) => {
      const session = sessionOf();
      session.getState().select({ shapes: [KEY_1], nodes: [] });
      const canvas = await canvasOf(session);
      if (!held) latchesOf(session).setState(key === "shiftKey" ? { constrain: true } : { noSnap: true });
      const mods = held ? { [key]: true } : {};
      const at = screenAt([140, 625]);
      const to = { clientX: at.clientX + 30, clientY: at.clientY + 8 };
      stamped.pointerDown(canvas, { ...at, ...mods, pointerId: 1, button: 0, buttons: 1, detail: 1 });
      stamped.pointerMove(canvas, { ...to, ...mods, pointerId: 1, buttons: 1 });
      stamped.pointerUp(canvas, { ...to, ...mods, pointerId: 1, button: 0 });
      const out = JSON.stringify(docNow(session.getState()).manifest);
      cleanup();
      return out;
    };
    const plain = JSON.stringify(docNow(sessionOf().getState()).manifest);
    const ctrl = await drag("ctrlKey", true);
    expect(await drag("ctrlKey", false)).toBe(ctrl);
    // a drag that changes the skin, its snapping held off either way
    expect(ctrl).not.toBe(plain);
    expect(await drag("shiftKey", false)).toBe(await drag("shiftKey", true));
  });
});

describe("the findings' drawer", () => {
  it("numbers a note in the note's tone and a finding to fix in the finding's red", async () => {
    const session = sessionOf();
    await canvasOf(session);
    act(() => {
      const st = session.getState();
      const findings = [
        { words: "a finding to fix", error: true },
        { words: "a note", error: false },
      ];
      st.setChecked(docNow(st), { findings, board: null, views: [] });
      st.showFindings(true);
    });
    const [fix, note] = within(screen.getByRole("list", { name: "Findings" })).getAllByRole("button");
    expect(fix?.querySelector('[aria-hidden="true"]')?.className).toMatch(/(^| )border-edit-finding( |$)/);
    expect(note?.querySelector('[aria-hidden="true"]')?.className).toMatch(/(^| )border-warning( |$)/);
    expect(note?.querySelector('[aria-hidden="true"]')?.className).not.toMatch(/edit-finding/);
  });

  it("keeps a product code whole on its line, and shows code in the code's face", async () => {
    const session = sessionOf();
    await canvasOf(session);
    act(() => {
      const st = session.getState();
      const words = "the look `grey` fits AB-12, not the NHL-4JX's board, under CC-BY-4.0";
      st.setChecked(docNow(st), { findings: [{ words, error: true }], board: null, views: [] });
      st.showFindings(true);
    });
    const [f] = within(screen.getByRole("list", { name: "Findings" })).getAllByRole("button");
    expect(f).toHaveTextContent("To fix: The look grey fits AB-12, not the NHL-4JX's board, under CC-BY-4.0");
    expect([...(f?.querySelectorAll(".whitespace-nowrap") ?? [])].map((e) => e.textContent)).toEqual([
      "AB-12",
      "NHL-4JX",
    ]);
    expect([...(f?.querySelectorAll("code") ?? [])].map((e) => e.textContent)).toEqual(["grey"]);
  });
});
