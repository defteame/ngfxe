// SPDX-License-Identifier: MPL-2.0
// The editor's canvas: the view's picture over its ground and its shapes on their layers (`./shapes.ts`), drawn in SVG
// in picture pixels, zoomed from half the fit to 64:1 and panned. The tool in hand (`./machines.ts`) takes the pointer
// and the keys; read-only (`phoneShaped`), the canvas's own press selects. Its bars are `./CanvasBars.ts`, its keys
// `./useCanvasKeys.ts`, its marks `./ringMarks.ts` and `./glyphs.ts`.
//
// - A press takes the editing model's pick (`model/skin-edit/pick.ts`), the same the hover shows; it becomes a drag
//   only past its pointer's threshold, so a click never changes the skin. Double clicks are counted here (a touch's
//   `detail` is unreliable); a lost capture cancels the gesture.
// - Pointer moves are taken once a frame; shapes are made once per document; the check runs once a press ends
//   (`./checks.ts`).
// - A second finger cancels the tool and restores the selection the first press took.

import {
  memo,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent,
  type RefObject,
} from "react";

import type { Skin5View } from "@ngfxe/core";
import { cn } from "@ngfxe/ui-kit/utils";
import { boxOf, pointOf } from "@ngfxe/ui-kit/frame";

import {
  listedName,
  movedShapes,
  outlineOf,
  placedShape,
  sameShape,
  SHAPE_LISTS,
  shapesOf,
  viewAt,
  withOutline,
  withoutShape,
  type Outline,
  type Pt,
  type ShapeKind,
  type ShapeRef,
  type SkinDoc,
} from "../../model/skin-edit/document";
import { listWords, setByHand } from "../../model/skin-edit/byHand";
import { extentOf, type Extent } from "../../model/skin-edit/geom";
import { handleId, marksOf, sameHandle } from "../../model/skin-edit/marks";
import { pick, takeable, type PickCtx } from "../../model/skin-edit/pick";
import { pieces } from "../../model/skin/ring";
import { expectedBox, type Placing } from "../../model/skin-edit/place";
import { REACH_PX, SLOP_PX } from "../../model/skin-edit/tools/common";
import { transformHandlesOf } from "../../model/skin-edit/tools/transform";
import type {
  DisplayOf,
  Ghost,
  Guide,
  HoverTarget,
  KeyIn,
  PointerIn,
  Preview,
  Tool,
  ToolCtx,
  ToolId,
  ToolOut,
  Selection,
} from "../../model/skin-edit/tools/tool";
import { dashes, errorText } from "../../shared/lib/text";
import { useTouch } from "../../shared/layout/touch";
import { holds } from "./hit";
import { MACHINES } from "./machines";
import { ScaleDialog } from "./ScaleDialog";
import {
  fitClear,
  oneToOne,
  panBy,
  PIXELATED_FROM,
  NO_INSET,
  roomOf,
  type Inset,
  type Loose,
  SELECTION_MOST,
  toPicture,
  toScreen,
  transformOf,
  zoomAbout,
  zoomToBox,
  zoomWords,
  type CanvasView,
  type Pair,
} from "./viewport";
import styles from "./Canvas.module.css";
import { readoutOf, TOOLS, useBarsInset } from "./CanvasBars";
import { CanvasFoot } from "./CanvasFoot";
import { SnapMirrorBar } from "./SnapMirrorBar";
import { ToolStrip } from "./ToolStrip";
import { FINGER_SCALE, MarkScale, type Data, type MarkKind } from "./glyphs";
import { KIND } from "./ringMarks";
import { DrawingMarks } from "./DrawingMarks";
import { Ghosts } from "./Ghosts";
import { OutlineMarks } from "./OutlineMarks";
import { RadiusReadout } from "./RadiusReadout";
import { ReachRing } from "./ReachRing";
import { TransformHandles } from "./TransformHandles";
import { CasedLine } from "./CasedLine";
import { CasedPath } from "./CasedPath";
import { HoverRing } from "./HoverRing";
import { HoverSpot } from "./HoverSpot";
import { Mark } from "./Mark";
import { MirrorMarks, useMirrorMarks } from "./MirrorMarks";
import { MirrorChips, mirrorChips } from "./MirrorChips";
import { CanvasChip, type ChipRole } from "./CanvasChip";
import { DRAWER_PX, findingShown, findingWords, spokenWords, stepOf } from "./findings";
import { FindingBadges } from "./FindingBadges";
import { FindingRings } from "./FindingRings";
import { FindingsDrawer } from "./FindingsDrawer";
import { DOUBLE_PX, keyOf, modHeld } from "./keys";
import { labelsAt, type Box } from "./guideLabels";
import { latchesOf } from "./latches";
import { rowAsksOf, type RowAsk } from "./rowAsks";
import { loupeDisc, LOUPE, rasterPicture, readoutWords, sizeWords, useLoupe } from "./pixels";
import { Loupe } from "./Loupe";
import { usePanelsOver } from "./Panels";
import { PixelGrid } from "./PixelGrid";
import { PlacingChip } from "./PlacingChip";
import { useCanvasKeys } from "./useCanvasKeys";
import { quiet, refuse, say, useVoice } from "./voice";
import {
  axisOfSession,
  docNow,
  shownView,
  useSession,
  useSessionStore,
  type Session,
  type SessionState,
} from "./session";
import { drawnShapes, pictureSize, pictureUrl, refId, viewWords, wordsOf, type Drawn, type Layer } from "./shapes";
import { roundHundredths } from "../../shared/lib/round";

/** The canvas's size before layout (a test's document lays nothing out). */
const NOMINAL: Pair = [960, 640];

/** A selected shape's line, CSS pixels: three times a layer's, in the points' blue, cased, so it reads on any
 *  picture. */
const SELECTED_WIDTH = 3;

/** What a press takes on a running phone, and so what the canvas shades when pressed. */
const PRESSED: readonly ShapeKind[] = ["key", "cap", "move"];

/** A view's millimetres per picture pixel, where it has a scale (null: none). */
function mmPerPx(v: Skin5View): number | null {
  return v.scale === undefined || !(v.scale > 0) ? null : 1 / v.scale;
}

/** The least size a shape stepped to by the page keys is shown at, screen pixels. */
const SHAPE_SHOWN_PX = 150;

/** The longest gap between a double click's presses, milliseconds (the distance: `./keys.ts`'s `DOUBLE_PX`). */
const DOUBLE_MS = 500;

/** The tools whose presses take shapes: a double click is two presses on one shape. */
const BY_SHAPE: ReadonlySet<ToolId> = new Set<ToolId>(["select", "points"]);

/** A wheel's line, screen pixels (for a wheel that counts in lines). */
const WHEEL_LINE_PX = 16;

/** How far every extent moved from `before` to `after` where all moved alike and kept their sizes, else null. */
function movedBy(before: readonly Extent[], after: readonly Extent[]): Pair | null {
  const first = before[0];
  const firstAfter = after[0];
  if (first === undefined || firstAfter === undefined || before.length !== after.length) return null;
  const dx = firstAfter[0] - first[0];
  const dy = firstAfter[1] - first[1];
  // alike to a ten-thousandth of a pixel
  const near = (a: number, b: number) => Math.abs(a - b) < 1e-4;
  const alike = before.every((b, i) => {
    const a = after[i];
    return (
      a !== undefined &&
      near(a[0] - b[0], dx) &&
      near(a[1] - b[1], dy) &&
      near(a[2] - b[2], dx) &&
      near(a[3] - b[3], dy)
    );
  });
  return alike ? [roundHundredths(dx), roundHundredths(dy)] : null;
}

function movedWords([dx, dy]: Pair): string {
  const part = (n: number, plus: string, minus: string) =>
    n === 0 ? null : `${String(Math.abs(n))} pixel${Math.abs(n) === 1 ? "" : "s"} ${n > 0 ? plus : minus}`;
  return [part(dx, "right", "left"), part(dy, "down", "up")].filter((w) => w !== null).join(" and ");
}

/** What a tool draws while it works: guides, the shape being drawn, mirror ghosts, the marquee, the cursor. */
interface Marks {
  tool: ToolId | null;
  guides: readonly Guide[];
  preview: Preview | null;
  ghost: readonly Ghost[] | null;
  readout: { readonly at: Pt; readonly words: string } | null;
  reachRing: { readonly at: Pt; readonly r: number } | null;
  marquee: Extent | null;
  cursor: string | null;
}

const NO_MARKS: Marks = {
  tool: null,
  guides: [],
  preview: null,
  ghost: null,
  readout: null,
  reachRing: null,
  marquee: null,
  cursor: null,
};

function boxPath(e: Extent): string {
  return `M ${String(e[0])} ${String(e[1])} H ${String(e[2])} V ${String(e[3])} H ${String(e[0])} Z`;
}

/** No display measured: a screen's aspect is the face's, which the core holds. */
const NO_DISPLAYS: readonly DisplayOf[] = [];

/** Two fingers' middle and their distance apart, screen pixels (the first two of `at`). */
function spreadOf(at: ReadonlyMap<number, Pair>): { mid: Pair; spread: number } {
  const [a, b] = [...at.values()];
  if (a === undefined || b === undefined) return { mid: a ?? [0, 0], spread: 0 };
  return { mid: [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], spread: Math.hypot(a[0] - b[0], a[1] - b[1]) };
}

function pointerKind(t: string): PointerIn["pointer"] {
  return t === "pen" ? "pen" : t === "touch" ? "touch" : "mouse";
}

/** A pointer's event kept until its frame. */
interface Snap {
  readonly id: number;
  readonly kind: string;
  readonly client: Pair;
  readonly buttons: number;
  readonly detail: number;
  readonly shift: boolean;
  readonly alt: boolean;
  readonly mod: boolean;
  readonly time: number;
}

/** Where a pointer is, CSS pixels. */
function clientOf(e: { readonly clientX: number; readonly clientY: number }): Pair {
  const at = pointOf(e);
  return [at.x, at.y];
}

function snapOf(e: PointerEvent): Snap {
  return {
    id: e.pointerId,
    kind: e.pointerType,
    client: clientOf(e),
    buttons: e.buttons,
    detail: e.detail,
    shift: e.shiftKey,
    alt: e.altKey,
    mod: e.ctrlKey || e.metaKey,
    time: e.timeStamp,
  };
}

/** How much a wheel's step zooms, per pixel of its delta. */
const WHEEL_ZOOM = 0.0025;

/** A layer's look (`./glyphs.ts`): fill, line colour (never a mark's) and its own dashes, so no layer is told by
 *  colour alone. */
const LOOK: Readonly<Record<Layer, { fill: string; line: string; dash?: string }>> = {
  frame: { fill: "fill-none", line: "stroke-edit-layer-plain", dash: "6 4" },
  screens: { fill: "fill-edit-layer-screen/10", line: "stroke-edit-layer-screen", dash: "2 3" },
  keys: { fill: "fill-edit-layer-key/10", line: "stroke-edit-layer-key" },
  caps: { fill: "fill-edit-layer-key/10", line: "stroke-edit-layer-key" },
  lights: { fill: "fill-edit-layer-light/10", line: "stroke-edit-layer-light", dash: "1 3" },
  moves: { fill: "fill-edit-layer-plain/5", line: "stroke-edit-layer-plain", dash: "8 3 2 3" },
};

/** A layer's line, CSS pixels. */
const LAYER_WIDTH = 1;

/** The room a view is drawn in: the canvas's size, what its bars and a panel over it cover at its edges, and the room
 *  without the foot's band with what its parts cover (`loose`). */
interface Room {
  readonly box: Pair;
  readonly inset: Inset;
  readonly loose: Loose;
}

/** The canvas's view as drawn: the person's, or the fit at the canvas's size now, clear of the foot's parts. */
function drawnView(canvas: CanvasView | null, view: Skin5View, box: Pair, inset: Inset, loose: Loose): CanvasView {
  return canvas === null || canvas.fit ? fitClear(view.frame, box, inset, loose) : canvas;
}

/** What the hover takes, as one word: the same hover again is no change. */
function hoverKey(t: HoverTarget | null): string {
  return t === null ? "" : JSON.stringify(t);
}

/** An element's laid-out size, kept as it changes (null until laid out), and the same in a ref for a listener. */
function useBoxSize(ref: RefObject<HTMLElement | null>): { size: Pair | null; now: RefObject<Pair | null> } {
  const [size, setSize] = useState<Pair | null>(null);
  const now = useRef<Pair | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el === null) return;
    const update = () => {
      const s: Pair = [el.clientWidth, el.clientHeight];
      now.current = s[0] > 0 && s[1] > 0 ? s : null;
      setSize((was) => (was !== null && was[0] === s[0] && was[1] === s[1] ? was : s));
    };
    update();
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(update) : undefined;
    ro?.observe(el);
    return () => {
      ro?.disconnect();
    };
  }, [ref]);
  return { size: size !== null && size[0] > 0 && size[1] > 0 ? size : null, now };
}

/** Keeps the same part of the picture in the room left by the bars and any panel over the canvas (`inset`) as it
 *  changes: an unfitted view moves by half a panel's width, a selection that stood whole stays whole (zoomed out as
 *  needed), a fitted view fits again. */
function useRoomKept(session: Session, inset: Inset, now: RefObject<Pair | null>): void {
  const was = useRef<Inset | null>(null);
  useLayoutEffect(() => {
    // not measured yet: nothing changed
    if (inset === NO_INSET) return;
    const before = was.current;
    was.current = inset;
    const st = session.getState();
    const box = now.current;
    const v = st.canvas;
    if (before === null || box === null || v === null || v.fit) return;
    const [ax, ay, aw, ah] = roomOf(box, before);
    const [bx, by, bw, bh] = roomOf(box, inset);
    const [dx, dy] = [ax + aw / 2 - (bx + bw / 2), ay + ah / 2 - (by + bh / 2)];
    if (dx === 0 && dy === 0) return;
    const kept: CanvasView = { ...v, centre: [v.centre[0] + dx / v.zoom, v.centre[1] + dy / v.zoom] };
    const d = docNow(st);
    const es = st.selection.shapes
      .map((r) => outlineOf(d, r))
      .filter((o): o is Outline => o !== undefined)
      .map(extentOf);
    const whole = (u: CanvasView, [x, y, w, h]: readonly [number, number, number, number], e: Extent) => {
      const [p, q] = [toScreen(u, [e[0], e[1]], box), toScreen(u, [e[2], e[3]], box)];
      return p[0] >= x && p[1] >= y && q[0] <= x + w && q[1] <= y + h;
    };
    if (es.length === 0) {
      st.setCanvas(kept);
      return;
    }
    const e: Extent = [
      Math.min(...es.map((x) => x[0])),
      Math.min(...es.map((x) => x[1])),
      Math.max(...es.map((x) => x[2])),
      Math.max(...es.map((x) => x[3])),
    ];
    const room = roomOf(box, inset);
    if (!whole(v, [ax, ay, aw, ah], e) || whole(kept, room, e)) {
      st.setCanvas(kept);
      return;
    }
    st.setCanvas(zoomToBox([e[0], e[1], Math.max(e[2] - e[0], 1), Math.max(e[3] - e[1], 1)], box, v.zoom, inset));
  }, [session, inset, now]);
}

/** What the canvas says where the look shown has no picture: a generic look, a model look, or none. */
const NO_PICTURE = {
  generic: "A generic look is drawn from colours; set them in Properties.",
  model: "This app does not draw 3D model looks. The model's file and credit are in Properties.",
  picture: "This look has no pictures.",
} as const;

export function Canvas({ readOnly = false }: { readOnly?: boolean }) {
  const view = useSession(shownView);
  const kind = useSession((s) => docNow(s).manifest.looks[s.view.look]?.kind ?? "picture");
  const said = useVoice((v) => v.said.words);
  const frame = useRef<HTMLDivElement>(null);
  const { size, now } = useBoxSize(frame);
  // a side panel shown over the canvas: the words in the part it leaves
  const panelsOver = usePanelsOver();
  const { over } = useBarsInset(frame, panelsOver);
  return (
    <div ref={frame} className="relative h-full min-h-0 min-w-0 overflow-hidden" data-skin-canvas="">
      {view === null ? (
        <>
          <p
            className="absolute inset-y-0 flex items-center justify-center p-6 text-body text-muted-foreground"
            style={{ left: over.left, right: over.right }}
          >
            {NO_PICTURE[kind]}
          </p>
          {/* the canvas's live region, so what is done on a look with no picture is heard */}
          <span className="sr-only" aria-live="polite">
            {said}
          </span>
        </>
      ) : (
        <ViewCanvas view={view} size={size} now={now} readOnly={readOnly} />
      )}
    </div>
  );
}

/** The canvas of a view at its laid-out size (`size`; `now` for a listener); `readOnly`: selected, never changed. */
function ViewCanvas({
  view,
  size,
  now,
  readOnly,
}: {
  view: Skin5View;
  size: Pair | null;
  now: RefObject<Pair | null>;
  readOnly: boolean;
}) {
  const session = useSessionStore();
  const doc = useSession(docNow);
  const at = useSession((s) => s.view);
  const pictures = useSession((s) => s.pictures);
  const pictureSizes = useSession((s) => s.pictureSizes);
  const canvas = useSession((s) => s.canvas);
  const layers = useSession((s) => s.layers);
  const locked = useSession((s) => s.locked);
  const ground = useSession((s) => s.ground);
  const area = useRef<HTMLDivElement>(null);
  const drawing = useRef<SVGSVGElement>(null);
  const said = useVoice((v) => v.said.words);
  const setSaid = (words: string) => {
    say(session, words);
  };
  const [grabbing, setGrabbing] = useState(false);
  const [lost, setLost] = useState<string | null>(null);
  const [space, setSpace] = useState(false);
  const [hover, setHover] = useState<HoverTarget | null>(null);
  const [held, setHeld] = useState<ShapeRef | null>(null);
  // a finger's press: what it covers (a radius's readout) is shown clear of it
  const [finger, setFinger] = useState(false);
  const bigMarks = useTouch();
  const selection = useSession((s) => s.selection);
  const tool = useSession((s) => s.tool);
  // no turn or scale handles where the selection holds a locked list's shape
  const handlesOn =
    tool === "select" && !readOnly && selection.shapes.every((r) => takeable({ shown: layers, locked }, r.kind));
  const drag = useRef<{ id: number; at: Pair } | null>(null);
  // the press under way; for the canvas's own press (read-only), whether it passed its threshold
  const press = useRef<{ id: number; at: Pair; kind: string; shape: ShapeRef | null; moved: boolean } | null>(null);
  const lastPress = useRef<{ at: Pair; time: number; clicks: number; shape: ShapeRef | null } | null>(null);
  // the pointer in canvas pixels (the zoom keys zoom about it); null: not over it
  const pointerAt = useRef<Pair | null>(null);
  const frames = useRef<{ pending: Snap | null; asked: number | null }>({ pending: null, asked: null });
  const running = useRef<{ id: ToolId; state: unknown } | null>(null);
  const fingers = useRef(new Map<number, Pair>());
  const pinch = useRef<{ mid: Pair; spread: number } | null>(null);
  // the selection at the first finger: a pinch restores it
  const beforeFingers = useRef<Selection | null>(null);
  const [marks, setMarks] = useState<Marks>(NO_MARKS);
  const loupe = useLoupe();
  // what the bars and a side panel shown over the canvas cover at its edges (`./CanvasBars.ts`, `./Panels.tsx`)
  const panelsOver = usePanelsOver();
  // the frame's shape: a short bar at the right (the findings) leaves the room that fits it the larger
  const aspect = view.frame[3] > 0 ? view.frame[2] / view.frame[3] : null;
  const laid = useBarsInset(area, panelsOver, aspect);
  const { insetRef: insetNow, over: overPanel, edges, looseRef } = laid;
  // the room held from a press to its release: a room changed mid-gesture (a panel shown, the window resized) moves
  // nothing under the pointer, and the view takes it at the release
  const [roomHeld, setRoomHeld] = useState<Room | null>(null);
  const heldRoom = useRef<Room | null>(null);
  const inset = roomHeld?.inset ?? laid.inset;
  const loose = roomHeld?.loose ?? laid.loose;
  useRoomKept(session, inset, now);
  const readout = readoutOf(session);
  const drawnId = `skin-canvas-${useId().replace(/[^\w-]/g, "")}`;
  // the scale tool's measure, waiting for its millimetres (`n` tells measures apart)
  const [measured, setMeasured] = useState<{ n: number; px: number } | null>(null);
  // the click that ends a press, kept from what the press opened: the next click, unless another press comes first
  // (or none comes within a second)
  const swallowClick = () => {
    const stop = (e: Event) => {
      e.stopPropagation();
      e.preventDefault();
      off();
    };
    const off = () => {
      window.removeEventListener("click", stop, true);
      window.removeEventListener("pointerdown", off, true);
      window.clearTimeout(later);
    };
    const later = window.setTimeout(off, 1000);
    window.addEventListener("click", stop, true);
    window.addEventListener("pointerdown", off, true);
  };

  const hoverTo = (t: HoverTarget | null) => {
    setHover((was) => (hoverKey(was) === hoverKey(t) ? was : t));
  };

  const current = (): { st: SessionState; view: Skin5View; v: CanvasView; box: Pair; inset: Inset } | null => {
    const st = session.getState();
    const shown = shownView(st);
    if (shown === null) return null;
    const room = heldRoom.current ?? { box: now.current ?? NOMINAL, inset: insetNow.current, loose: looseRef.current };
    const { box, inset: bars } = room;
    return { st, view: shown, v: drawnView(st.canvas, shown, box, bars, room.loose), box, inset: bars };
  };
  // the room as drawn held at a press (a second finger's keeps the first's), let go once no press, drag or pinch is left
  const holdRoom = (room: Room) => {
    if (heldRoom.current !== null) return;
    heldRoom.current = room;
    setRoomHeld(room);
  };
  const freeRoom = () => {
    if (heldRoom.current === null || press.current !== null || drag.current !== null || pinch.current !== null) return;
    heldRoom.current = null;
    setRoomHeld(null);
  };
  const zoomTo = (factor: number, about?: Pair) => {
    const c = current();
    if (c === null) return;
    const centre: Pair = [c.box[0] / 2, c.box[1] / 2];
    const v = zoomAbout(
      c.v,
      c.v.zoom * factor,
      about ?? centre,
      c.box,
      c.view.frame,
      pictureSize(docNow(c.st), c.view, c.st.pictureSizes),
      c.inset,
    );
    c.st.setCanvas(v.fit ? null : v);
    setSaid(v.fit ? "Fitted" : `Zoom ${zoomWords(v.zoom)}`);
  };
  const fit = () => {
    session.getState().setCanvas(null);
    setSaid("Fitted");
  };
  const actualSize = () => {
    const c = current();
    if (c === null) return;
    c.st.setCanvas(oneToOne(c.v));
    setSaid("Zoom 1:1");
  };
  const toSelection = () => {
    const c = current();
    if (c === null) return;
    const d = docNow(c.st);
    const es = c.st.selection.shapes
      .map((r) => outlineOf(d, r))
      .filter((o): o is Outline => o !== undefined)
      .map(extentOf);
    if (es.length === 0) return;
    const [x0, y0] = [Math.min(...es.map((e) => e[0])), Math.min(...es.map((e) => e[1]))];
    const [x1, y1] = [Math.max(...es.map((e) => e[2])), Math.max(...es.map((e) => e[3]))];
    const v = zoomToBox([x0, y0, Math.max(x1 - x0, 1), Math.max(y1 - y0, 1)], c.box, SELECTION_MOST, c.inset);
    c.st.setCanvas(v);
    setSaid(`Zoom ${zoomWords(v.zoom)}`);
  };
  const showShape = (r: ShapeRef) => {
    const c = current();
    if (c === null) return;
    c.st.select({ shapes: [r], nodes: [] });
    setSaid(`${wordsOf(c.view, r)} selected`);
    const o = outlineOf(docNow(c.st), r);
    if (o !== undefined) showExtent(extentOf(o));
  };
  // shapes brought into sight where any part is outside the room the bars leave, at their zoom (a row pressed in the
  // structure)
  const intoSight = (refs: readonly ShapeRef[]) => {
    const c = current();
    if (c === null) return;
    const d = docNow(c.st);
    const es = refs
      .map((r) => outlineOf(d, r))
      .filter((o): o is Outline => o !== undefined)
      .map(extentOf);
    if (es.length === 0) return;
    const [x0, y0] = [Math.min(...es.map((e) => e[0])), Math.min(...es.map((e) => e[1]))];
    const [x1, y1] = [Math.max(...es.map((e) => e[2])), Math.max(...es.map((e) => e[3]))];
    const [rx, ry, rw, rh] = roomOf(c.box, c.inset);
    const [a, b] = [toScreen(c.v, [x0, y0], c.box), toScreen(c.v, [x1, y1], c.box)];
    if (a[0] >= rx && a[1] >= ry && b[0] <= rx + rw && b[1] <= ry + rh) return;
    c.st.setCanvas(zoomToBox([x0, y0, Math.max(x1 - x0, 1), Math.max(y1 - y0, 1)], c.box, c.v.zoom, c.inset));
  };
  // a part of the picture shown: zoomed in where under 150 screen pixels (8:1 at most), centred where out of sight
  const showExtent = ([x0, y0, x1, y1]: Extent) => {
    const c = current();
    if (c === null) return;
    const side = Math.max(x1 - x0, y1 - y0, 1);
    const shape: [number, number, number, number] = [x0, y0, Math.max(x1 - x0, 1), Math.max(y1 - y0, 1)];
    const [rx, ry, rw, rh] = roomOf(c.box, c.inset);
    const [a, b] = [toScreen(c.v, [x0, y0], c.box), toScreen(c.v, [x1, y1], c.box)];
    const inSight = a[0] >= rx && a[1] >= ry && b[0] <= rx + rw && b[1] <= ry + rh;
    if (side * c.v.zoom < SHAPE_SHOWN_PX) {
      c.st.setCanvas(zoomToBox(shape, c.box, Math.min(SHAPE_SHOWN_PX / side, SELECTION_MOST), c.inset));
    } else if (!inSight) {
      c.st.setCanvas(zoomToBox(shape, c.box, c.v.zoom, c.inset));
    }
  };
  // a finding shown (`./findings.ts`): its view and shape, brought into view at 8:1 at most beside the drawer
  const showFinding = (i: number) => {
    const st = session.getState();
    const findings = st.checked?.result.findings ?? [];
    const f = findings[i];
    if (f === undefined) return;
    findingShown(session).setState({ at: i });
    st.reveal(f);
    const words = spokenWords(findingWords(f, docNow(st).manifest.looks));
    setSaid(`Finding ${String(i + 1)} of ${String(findings.length)}: ${words}`);
    const c = current();
    const [r] = c?.st.selection.shapes ?? [];
    const o = c === null || r === undefined ? undefined : outlineOf(docNow(c.st), r);
    if (c === null || o === undefined) return;
    const [x0, y0, x1, y1] = extentOf(o);
    const bars = c.inset;
    const room = c.st.findingsOpen ? { ...bars, right: bars.right + DRAWER_PX } : bars;
    c.st.setCanvas(zoomToBox([x0, y0, Math.max(x1 - x0, 1), Math.max(y1 - y0, 1)], c.box, SELECTION_MOST, room));
  };
  // the touch bar's Tab and Shift+Tab; said where the tool steps through no points
  const stepPoint = (dir: 1 | -1) => {
    const handled =
      machine !== undefined &&
      keyTo(machine, new KeyboardEvent("keydown", { key: "Tab", code: "Tab", shiftKey: dir < 0 }), "down");
    if (!handled) refuse(session, "Select a shape to step through its points");
  };
  const stepFinding = (dir: 1 | -1) => {
    const n = session.getState().checked?.result.findings.length ?? 0;
    const i = stepOf(findingShown(session).getState().at, n, dir);
    if (i === null) setSaid("No findings");
    else showFinding(i);
  };
  const pan = (d: Pair) => {
    const c = current();
    if (c !== null) c.st.setCanvas(panBy(c.v, d));
  };
  // a screen point in canvas pixels: by the drawing's own matrix where laid out (exact at any window scale), else by
  // the box
  const local = (client: Pair): Pair => {
    // (a test's document draws nothing and has no matrix)
    const svg = drawing.current as { getScreenCTM?: () => DOMMatrix | null } | null;
    const m = svg?.getScreenCTM?.();
    if (m != null && m.a !== 0 && m.d !== 0) return [(client[0] - m.e) / m.a, (client[1] - m.f) / m.d];
    const r = boxOf(area.current);
    return r === undefined ? client : [client[0] - r.left, client[1] - r.top];
  };
  const pickOf = (st: SessionState, zoom: number, kind: string): PickCtx => ({
    doc: docNow(st),
    view: st.view,
    layers: { shown: st.layers, locked: st.locked },
    zoom,
    pointer: pointerKind(kind),
  });
  const choose = (hit: ShapeRef | null, adding: boolean) => {
    const st = session.getState();
    const was = st.selection.shapes;
    const had = hit !== null && was.some((r) => sameShape(r, hit));
    const shapes = hit === null ? [] : !adding ? [hit] : had ? was.filter((r) => !sameShape(r, hit)) : [...was, hit];
    st.select({ shapes, nodes: [] });
    const shown = shownView(st);
    const words = hit === null || shown === null ? "" : wordsOf(shown, hit);
    setSaid(hit === null ? "Nothing selected" : `${words} ${adding && had ? "unselected" : "selected"}`);
  };

  // the tool's machine (`./machines.ts`): events in picture pixels in, a step, selection, hover, marks or pan out
  const machine = readOnly ? undefined : MACHINES[tool];
  const ctxOf = (st: SessionState, zoom: number): ToolCtx => {
    const held = axisOfSession(st);
    return {
      doc: docNow(st),
      view: st.view,
      selection: st.selection,
      snapping: st.snapping,
      mirror: st.mirror,
      // the axis set by hand on this view; without it, the view's own (the tools find it)
      ...(held.hand ? { axis: held.axis } : {}),
      axisLocked: st.axisLocked,
      ...(st.radius === null ? {} : { radius: st.radius }),
      reach: st.reach,
      ...(st.clipboard === null ? {} : { clipboard: st.clipboard }),
      ...(st.placing === null ? {} : { target: st.placing.target }),
      zoom,
      finger: bigMarks,
      displays: NO_DISPLAYS,
      layers: { shown: st.layers, locked: st.locked },
    };
  };
  const stateOf = (m: Tool<unknown>): unknown => {
    if (running.current?.id !== m.id) running.current = { id: m.id, state: m.start() };
    return running.current.state;
  };
  // what a gesture changes, said when it ends: the shapes it began on, where they were, and how many the view held
  const gesture = useRef<{
    refs: ShapeRef[];
    before: Extent[];
    label: string;
    held: number;
    group: string | undefined;
    pinned: string[];
  } | null>(null);
  const extents = (d: SkinDoc, refs: readonly ShapeRef[]): Extent[] =>
    refs.map((r) => {
      const o = outlineOf(d, r);
      return o === undefined ? [0, 0, 0, 0] : extentOf(o);
    });
  const ended = () => {
    const g = gesture.current;
    gesture.current = null;
    // the editor as the gesture's last step left it, not as the ending event found it
    const st = session.getState();
    const shown = shownView(st);
    if (g === null || shown === null) return;
    const doc = docNow(st);
    // deleted shapes: a list's index then names the next one, so the step's own words are said (`delete key 1`) what it
    // set by hand, said after it and in the hint line
    const hand = g.pinned.length === 0 ? "" : ", set by hand";
    if (g.pinned.length > 0 && st.placing === null) {
      const who = listWords(g.pinned);
      st.setHint(
        `${who.charAt(0).toUpperCase()}${who.slice(1)} set by hand: the fit does not move ${g.pinned.length === 1 ? "it" : "them"}`,
      );
    }
    if (g.refs.length === 0 || shapesOf(doc, st.view).length < g.held) {
      setSaid(`${g.label}${hand}`);
      return;
    }
    const after = extents(doc, g.refs);
    const [one, two] = g.refs;
    const what =
      g.refs.length === 1 && one !== undefined
        ? wordsOf(shown, one)
        : g.refs.length === 2 && one !== undefined && two !== undefined
          ? `${wordsOf(shown, one)} and ${wordsOf(shown, two)}`
          : `${String(g.refs.length)} shapes`;
    const by = movedBy(g.before, after);
    setSaid(
      by === null || (by[0] === 0 && by[1] === 0)
        ? `${what} reshaped${hand}`
        : `${what} moved ${movedWords(by)}${hand}`,
    );
  };
  const lastDrawn = useRef<Outline | null>(null);
  // a shape placed for the row being placed (`again`: redrawn): the chain moves on and the hint says what comes next
  // ("Key volup placed · next: voldown · A: edit it")
  const placedOn = (ref: ShapeRef, again: boolean, how = "placed") => {
    const st = session.getState();
    // a refusal about the drawing just closed ("Escape again discards 3 points") is withdrawn
    quiet(session);
    if (!again) lastDrawn.current = outlineOf(docNow(st), ref) ?? lastDrawn.current;
    st.placedNext();
    const next = session.getState().placing;
    const shown = shownView(session.getState());
    const words = shown === null ? "" : wordsOf(shown, ref);
    const what = `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
    if (again) {
      setSaid(`${what} drawn again`);
      st.setHint(`${what} drawn again · A: edit it`);
    } else {
      setSaid(next === null ? `All ${ALL_PLACED[ref.kind]} placed` : `${what} ${how} · Placing ${next.name}`);
      st.setHint(next === null ? `${what} ${how} · A: edit it` : `${what} ${how} · next: ${next.name} · A: edit it`);
    }
  };
  // Ctrl+D while a row is placed: the last outline, moved to where the row is expected (`model/skin-edit/place.ts`);
  // the refusal said where there is nothing to repeat or no place expected
  const repeatLast = () => {
    const st = session.getState();
    const p = st.placing;
    if (readOnly) return;
    if (p === null || p.redraw !== undefined) {
      refuse(session, "Place a row first: Ctrl+D repeats the last outline on it");
      return;
    }
    const last = lastDrawn.current;
    if (last === null) {
      refuse(session, `Nothing to repeat: draw ${p.name} first`);
      return;
    }
    const doc = docNow(st);
    const e = expectedBox(doc, st.view, p, axisOfSession(st).axis);
    if (e === undefined) {
      refuse(session, `No expected place for ${p.name}: draw it`);
      return;
    }
    const [x0, y0, x1, y1] = extentOf(last);
    const by: Pt = [(e[0] + e[2]) / 2 - (x0 + x1) / 2, (e[1] + e[3]) / 2 - (y0 + y1) / 2];
    let placed;
    try {
      placed = placedShape(doc, st.view, p.target, last);
    } catch (err) {
      refuse(session, errorText(err));
      return;
    }
    const moved = setByHand(doc, movedShapes(placed.doc, [placed.ref], by), st.view).doc;
    const shown = viewAt(moved, st.view);
    st.change(moved, { label: `draw ${shown === undefined ? p.name : wordsOf(shown, placed.ref)}` });
    st.endGesture();
    st.select({ shapes: [placed.ref], nodes: [] });
    placedOn(placed.ref, false, "placed as the last outline");
  };
  const skipRow = () => {
    const st = session.getState();
    const p = st.placing;
    if (p === null || p.redraw !== undefined) return false;
    st.placedNext();
    const next = session.getState().placing;
    setSaid(next === null ? `${p.name} skipped · nothing left to place` : `${p.name} skipped · Placing ${next.name}`);
    st.setHint(null);
    return true;
  };
  const done = (m: Tool<unknown>, given: ToolOut<unknown>) => {
    running.current = { id: m.id, state: given.state };
    const st = session.getState();
    const out = redrawn(st, given);
    if (out.doc !== undefined) {
      // a step of another kind than the open gesture (a Delete during nudges): that gesture ends and this one is said
      // in its own words
      if (gesture.current !== null && gesture.current.group !== out.step?.group) {
        st.endGesture();
        gesture.current = null;
      }
      if (gesture.current === null) {
        const refs = [
          ...st.selection.shapes,
          ...st.selection.nodes.map((n) => n.shape),
          ...(out.partners ?? []),
        ].filter((r, i, all) => all.findIndex((x) => sameShape(x, r)) === i);
        const doc = docNow(st);
        gesture.current = {
          refs,
          before: extents(doc, refs),
          label: out.step?.label ?? "Changed",
          held: shapesOf(doc, st.view).length,
          group: out.step?.group,
          pinned: [],
        };
      }
      const group = out.step?.group;
      // a key or cap drawn, reshaped or moved by hand is set by hand in the same step; a paste or a cut keeps the
      // shapes as they were
      const label = out.step?.label ?? "Change";
      const hand = /^(paste|cut) /.test(label) ? null : setByHand(docNow(st), out.doc, st.view);
      if (hand !== null) {
        const g = gesture.current;
        for (const w of hand.pinned) if (!g.pinned.includes(w)) g.pinned.push(w);
      }
      st.change(hand?.doc ?? out.doc, { label, ...(group === undefined ? {} : { group }) });
    }
    if (out.discard === true) {
      // cancelled: the gesture's step dropped, if it made one
      const g = gesture.current;
      gesture.current = null;
      if (g !== null) {
        st.discard();
        setSaid(`${g.label}: cancelled`);
      }
    } else if (out.step?.close === true || out.close === true) {
      st.endGesture();
      ended();
    } else if (out.doc !== undefined && out.step?.group === undefined) {
      ended();
    }
    if (out.selection !== undefined) st.select(out.selection);
    if (out.tool !== undefined) st.setTool(out.tool);
    // a shape drawn for the row being placed: the chain moves on and the hint says what comes next
    if (out.placed !== undefined && st.placing !== null) placedOn(out.placed, st.placing.redraw !== undefined);
    if (out.said !== undefined) refuse(session, out.said);
    if (out.measured !== undefined) {
      const px = out.measured.px;
      // asked as the press ends: the click that ends it (a finger's tap lands on what opens under it) is not the dialog's
      swallowClick();
      setMeasured((was) => ({ n: (was?.n ?? 0) + 1, px }));
    }
    if (out.pan !== undefined) pan(out.pan);
    if (out.axis !== undefined) st.setAxis(out.axis);
    if (out.reach !== undefined) st.setReach(out.reach);
    if (out.clipboard !== undefined) st.setClipboard(out.clipboard);
    if (out.hover !== undefined) {
      hoverTo(out.hover?.target ?? null);
      st.setHint(out.hover?.words ?? null);
    }
    const cursor = out.hover?.cursor ?? out.cursor;
    if (
      out.guides !== undefined ||
      out.preview !== undefined ||
      out.ghost !== undefined ||
      out.readout !== undefined ||
      out.reachRing !== undefined ||
      out.marquee !== undefined ||
      cursor !== undefined
    ) {
      setMarks((was) => {
        const mine = was.tool === m.id ? was : { ...NO_MARKS, tool: m.id };
        const next: Marks = {
          tool: m.id,
          guides: out.guides ?? mine.guides,
          preview: out.preview === undefined ? mine.preview : out.preview,
          ghost: out.ghost === undefined ? mine.ghost : out.ghost,
          readout: out.readout === undefined ? mine.readout : out.readout,
          reachRing: out.reachRing === undefined ? mine.reachRing : out.reachRing,
          marquee: out.marquee === undefined ? mine.marquee : out.marquee,
          cursor: cursor ?? mine.cursor,
        };
        const same =
          next.tool === was.tool &&
          next.guides === was.guides &&
          next.preview === was.preview &&
          next.ghost === was.ghost &&
          next.readout === was.readout &&
          next.reachRing === was.reachRing &&
          next.marquee === was.marquee &&
          next.cursor === was.cursor;
        return same ? was : next;
      });
    }
  };
  const pointerTo = (m: Tool<unknown>, s: Snap, type: PointerIn["type"], clicks = 1) => {
    const c = current();
    if (c === null) return;
    const pin: PointerIn = {
      type,
      at: toPicture(c.v, local(s.client), c.box),
      clicks,
      // the touch latches stand in for Shift and Ctrl held (`./latches.ts`)
      shift: s.shift || latchesOf(session).getState().constrain,
      alt: s.alt,
      mod: s.mod || latchesOf(session).getState().noSnap,
      pointer: pointerKind(s.kind),
      buttons: s.buttons,
      time: s.time,
    };
    done(m, m.pointer(stateOf(m), pin, ctxOf(c.st, c.v.zoom)));
  };
  const keyTo = (m: Tool<unknown>, e: KeyboardEvent, type: KeyIn["type"]): boolean => {
    const c = current();
    if (c === null) return false;
    const kin: KeyIn = {
      type,
      key: keyOf(e),
      code: e.code,
      repeat: e.repeat,
      shift: e.shiftKey,
      alt: e.altKey,
      mod: modHeld(e),
      time: e.timeStamp,
    };
    // the points selected before the key: what an Escape deselects
    const held = c.st.selection.nodes.length;
    const out = m.key(stateOf(m), kin, ctxOf(c.st, c.v.zoom));
    done(m, out);
    if (type === "down" && e.key === "Escape" && out.handled === true && out.discard !== true) {
      if (out.tool !== undefined) setSaid(TOOLS.find((t) => t.id === out.tool)?.words ?? "");
      else if (out.selection?.shapes.length === 0) setSaid("Nothing selected");
      else if (out.selection !== undefined) setSaid(held === 1 ? "Point deselected" : "Points deselected");
    }
    return out.handled === true;
  };

  // whether the press may place a point by dragging, which the loupe is for (never a marquee or a pan)
  const placesPoint = (st: SessionState, zoom: number, p: Pt, taken: ShapeRef | undefined): boolean => {
    if (DRAWS.has(tool)) return true;
    const reach = REACH_PX.touch / Math.max(zoom, 1e-6);
    const d = docNow(st);
    if (tool === "select")
      return (
        taken !== undefined ||
        (handlesOn &&
          transformHandlesOf(d, st.selection.shapes, zoom).some(
            (h) => Math.abs(h.at[0] - p[0]) <= reach && Math.abs(h.at[1] - p[1]) <= reach,
          ))
      );
    if (tool !== "points") return false;
    return st.selection.shapes.some((r) => {
      const o = outlineOf(d, r);
      if (o === undefined) return false;
      const [x0, y0, x1, y1] = extentOf(o);
      return p[0] >= x0 - reach && p[0] <= x1 + reach && p[1] >= y0 - reach && p[1] <= y1 + reach;
    });
  };
  // a press's clicks: near and soon after the last press it is its second, and with a tool that takes shapes only on
  // the same shape (key 1 then key 2 are two first presses). A press after a drag is a first press (`pressEnded`).
  const clicksOf = (s: Snap, shape: ShapeRef | null): number => {
    const was = lastPress.current;
    const t = s.time;
    const near =
      was !== null &&
      t - was.time <= DOUBLE_MS &&
      Math.hypot(s.client[0] - was.at[0], s.client[1] - was.at[1]) <= DOUBLE_PX[pointerKind(s.kind)];
    const same =
      was !== null &&
      (!BY_SHAPE.has(tool) || (was.shape === null ? shape === null : shape !== null && sameShape(was.shape, shape)));
    const clicks = same ? Math.max(near ? was.clicks + 1 : 1, s.detail) : 1;
    lastPress.current = { at: s.client, time: t, clicks, shape };
    return clicks;
  };
  // a pointer move: the canvas's own pan or press, else the machine's; with neither, the hover
  const moved = (s: Snap) => {
    const d = drag.current;
    if (d?.id === s.id) {
      pan([s.client[0] - d.at[0], s.client[1] - d.at[1]]);
      d.at = s.client;
      return;
    }
    const p = press.current;
    if (p !== null && p.id === s.id) {
      // a press past its pointer's threshold is a drag, whoever takes it
      if (Math.hypot(s.client[0] - p.at[0], s.client[1] - p.at[1]) > SLOP_PX[pointerKind(p.kind)]) p.moved = true;
      if (machine === undefined) return;
    }
    if (space || grabbing) {
      hoverTo(null);
      return;
    }
    if (machine !== undefined) {
      pointerTo(machine, s, "move");
      return;
    }
    const c = current();
    if (c === null || p !== null) return;
    const hit = pick(pickOf(c.st, c.v.zoom, s.kind), toPicture(c.v, local(s.client), c.box));
    hoverTo(hit === undefined ? null : { kind: "shape", ref: hit });
  };
  // the move kept for its frame is taken first (a press, release or cancel follows every earlier move)
  const settle = () => {
    const f = frames.current;
    const s = f.pending;
    f.pending = null;
    if (f.asked !== null) cancelAnimationFrame(f.asked);
    f.asked = null;
    if (s !== null) moved(s);
  };
  // a move is taken at once; later moves in that frame wait for the next one, the latest taken
  const queue = (s: Snap) => {
    const f = frames.current;
    if (f.asked !== null) {
      f.pending = s;
      return;
    }
    moved(s);
    const tick = () => {
      const next = f.pending;
      f.pending = null;
      if (next === null) {
        f.asked = null;
        return;
      }
      moved(next);
      f.asked = requestAnimationFrame(tick);
    };
    f.asked = requestAnimationFrame(tick);
  };
  useEffect(() => {
    const f = frames.current;
    return () => {
      if (f.asked !== null) cancelAnimationFrame(f.asked);
    };
  }, []);
  // a row armed (Place, Redraw, the chain): its expected place is shown, at once for Place and Redraw, after a double
  // click's time for the chain (a closing click may still be pressing)
  const placingNow = useSession((s) => s.placing);
  const toExpected = useRef<(p: Placing) => void>(() => undefined);
  useEffect(() => {
    toExpected.current = (p) => {
      const st = session.getState();
      const e = expectedBox(docNow(st), st.view, p, axisOfSession(st).axis);
      if (e !== undefined) showExtent(e);
    };
  });
  const armed = useRef<Placing | null>(null);
  useEffect(() => {
    const was = armed.current;
    armed.current = placingNow;
    if (placingNow === null || readOnly) return undefined;
    if (was === null) {
      toExpected.current(placingNow);
      return undefined;
    }
    const later = setTimeout(() => {
      toExpected.current(placingNow);
    }, CHAIN_FRAME_MS);
    return () => {
      clearTimeout(later);
    };
  }, [placingNow, readOnly]);
  // what the structure asks (`./rowAsks.ts`): a row's shapes brought into view (as Shift+2), into sight (zoom kept), or
  // deleted as Delete does
  const answer = useRef<(a: RowAsk) => void>(() => undefined);
  useEffect(() => {
    answer.current = (a) => {
      if (a.kind === "show") {
        intoSight(a.refs);
        return;
      }
      if (readOnly) return;
      const st = session.getState();
      st.select({ shapes: [...a.refs], nodes: [] });
      if (a.kind === "frame") {
        toSelection();
        return;
      }
      const select = MACHINES.select;
      if (select === undefined) return;
      if (st.tool !== "select") st.setTool("select");
      keyTo(select, new KeyboardEvent("keydown", { key: "Delete", code: "Delete" }), "down");
    };
  });
  useEffect(
    () =>
      rowAsksOf(session).subscribe((s, was) => {
        if (s.ask !== null && s.ask !== was.ask) answer.current(s.ask);
      }),
    [session],
  );
  // the document changed without a press (a key, Undo, Redo, a typed field): the hovered mark may be another now, so
  // its ring goes until the pointer moves
  useEffect(() => {
    if (press.current === null) setHover(null);
  }, [doc]);
  const pressEnded = (s: Snap, type: "up" | "cancel") => {
    const p = press.current;
    press.current = null;
    setHeld(null);
    // a drag is no click: the next press is a first press
    if (p?.moved === true) lastPress.current = null;
    if (machine !== undefined) {
      pointerTo(machine, s, type);
      session.getState().setGesture(false);
      return;
    }
    if (type === "up" && p !== null && !p.moved) choose(p.shape, s.shift);
  };

  useCanvasKeys({
    area,
    pointerAt,
    machine,
    keyTo,
    setSpace,
    setSaid,
    choose,
    pan,
    zoomTo,
    fit,
    actualSize,
    toSelection,
    showShape,
    stepFinding,
    repeatLast,
    skipRow,
  });

  // the wheel's own listener can stop the page scrolling (React's are passive)
  useLayoutEffect(() => {
    const el = area.current;
    if (el === null) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const unit = e.deltaMode === 1 ? WHEEL_LINE_PX : e.deltaMode === 2 ? (now.current ?? NOMINAL)[1] : 1;
      if (e.ctrlKey || e.metaKey) {
        // about the pointer's last move, finer than the wheel's whole pixels
        const at = local(clientOf(e));
        const moved = pointerAt.current;
        const about = moved !== null && Math.abs(moved[0] - at[0]) <= 1 && Math.abs(moved[1] - at[1]) <= 1 ? moved : at;
        zoomTo(Math.exp(-e.deltaY * unit * WHEEL_ZOOM), about);
      } else {
        pan([-e.deltaX * unit, -e.deltaY * unit]);
      }
    };
    // a quick drag would end in the browser's fling, and the tap that stops a fling is never delivered: the next
    // control would need a second tap
    const touchMove = (e: TouchEvent) => {
      if (e.cancelable) e.preventDefault();
    };
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("touchmove", touchMove, { passive: false });
    return () => {
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("touchmove", touchMove);
    };
  });

  const box = roomHeld?.box ?? size ?? NOMINAL;
  const v = drawnView(canvas, view, box, inset, loose);
  const [pw, ph] = pictureSize(doc, view, pictureSizes);
  const file = view.picture.file;
  const raster = rasterPicture(file);
  const url = pictureUrl(doc, pictures, file);
  const all = useMemo(() => drawnShapes(doc, at), [doc, at]);
  const shapes = useMemo(() => all.filter((s) => layers[s.layer]), [all, layers]);
  const name = `${viewWords(view)} of ${dashes(doc.manifest.title)}`;
  const heldShape = held === null ? undefined : shapes.find((s) => sameShape(s.ref, held));
  const hovered = hover?.kind === "shape" ? shapes.find((s) => sameShape(s.ref, hover.ref)) : undefined;
  const hoveredPoint = ((): { at: Pair; kind: MarkKind; of: string } | undefined => {
    if (hover?.kind === "close") return { at: hover.at, kind: "corner", of: "close" };
    if (hover?.kind === "drawn") return { at: hover.at, kind: "corner", of: `drawn:${String(hover.i)}` };
    if (hover?.kind !== "node") return undefined;
    const o = outlineOf(doc, hover.node.shape, hover.node.hole);
    if (o === undefined) return undefined;
    const mine = selection.nodes
      .filter((n) => sameShape(n.shape, hover.node.shape) && (n.hole === true) === (hover.node.hole === true))
      .map((n) => n.handle);
    const m = marksOf(o, {
      zoom: v.zoom,
      selected: mine,
      hover: hover.node.handle,
      controls: tool === "points",
      finger: bigMarks,
    }).find((x) => sameHandle(x.handle, hover.node.handle));
    return m === undefined ? undefined : { at: m.at, kind: KIND[m.glyph], of: handleId(m.handle) };
  })();
  const hoveredSide = ((): { d: string; at: Pair; of: string } | undefined => {
    if (hover?.kind !== "side" && hover?.kind !== "arc") return undefined;
    const o = outlineOf(doc, hover.shape, hover.hole);
    if (o?.kind !== "ring") return undefined;
    const n = (q: readonly [number, number]) => `${String(q[0])} ${String(q[1])}`;
    const d = pieces(o.ring)
      .filter((q) =>
        hover.kind === "side"
          ? q.kind !== "corner" && q.side === hover.side
          : q.kind === "corner" && q.point === hover.point,
      )
      .map((q) =>
        q.kind === "line" ? `M ${n(q.a)} L ${n(q.b)}` : `M ${n(q.p[0])} C ${n(q.p[1])} ${n(q.p[2])} ${n(q.p[3])}`,
      )
      .join(" ");
    const of = hover.kind === "side" ? `side:${String(hover.side)}` : `arc:${String(hover.point)}`;
    return d === "" ? undefined : { d, at: hover.at, of };
  })();
  // the marks a guide's label keeps clear of (worked out only where a label is drawn)
  const labelAvoid = (): Pair[] =>
    [
      ...(handlesOn ? transformHandlesOf(doc, selection.shapes, v.zoom).map((h) => h.at) : []),
      ...shapes
        .filter(
          (s) =>
            (tool === "points" && selection.shapes.some((r) => sameShape(r, s.ref))) ||
            selection.nodes.some((n) => sameShape(n.shape, s.ref)),
        )
        .flatMap((s) =>
          marksOf(s.outline, {
            zoom: v.zoom,
            selected: selection.nodes.filter((n) => sameShape(n.shape, s.ref) && n.hole !== true).map((n) => n.handle),
            controls: tool === "points",
            finger: bigMarks,
          }).map((m) => m.at),
        ),
    ].map((p) => toScreen(v, p, box));
  const cursor = grabbing || space ? null : marks.tool === tool ? marks.cursor : null;
  const k = 1 / v.zoom;
  const onScreen = (p: Pt): Pt => toScreen(v, p, box);
  const mirrorDrawn = useMirrorMarks(v.zoom, !readOnly);
  // the words over the canvas: the radius, a box's size, the guides' gaps; while the loupe shows, what the drag reads
  // is its caption and every other label keeps clear of it
  const mine = marks.tool === tool;
  const radiusNow = mine ? marks.readout : null;
  const preview = mine ? marks.preview : null;
  const sized = preview !== null && preview.drawing !== true && SIZED.has(tool) ? extentOf(preview.outline) : null;
  const sizeChip =
    sized === null
      ? null
      : {
          at: [onScreen([(sized[0] + sized[2]) / 2, sized[3]])[0], onScreen([0, sized[3]])[1] + SIZE_GAP_PX] as Pt,
          words: sizeWords(sized[2] - sized[0], sized[3] - sized[1], mmPerPx(view)),
        };
  const gaps = (mine ? marks.guides : []).flatMap((g) =>
    g.kind === "line" && g.label !== undefined ? [{ from: onScreen(g.from), to: onScreen(g.to), words: g.label }] : [],
  );
  const pressAt = loupe.at;
  const nearest =
    pressAt === null
      ? -1
      : gaps.reduce((best, g, i) => {
          const far = (x: { from: Pt; to: Pt }) =>
            Math.hypot((x.from[0] + x.to[0]) / 2 - pressAt[0], (x.from[1] + x.to[1]) / 2 - pressAt[1]);
          const b = gaps[best];
          return best < 0 || b === undefined || far(g) < far(b) ? i : best;
        }, -1);
  // the caption carries the hook of what it reads (the tests find the radius's readout by it)
  const caption: { words: string; role: ChipRole; data: Data } | null =
    pressAt === null
      ? null
      : radiusNow !== null
        ? { words: radiusNow.words, role: "control", data: { "data-radius-readout": "" } }
        : sizeChip !== null
          ? { words: sizeChip.words, role: "point", data: { "data-drawing-size": "" } }
          : nearest >= 0
            ? { words: gaps[nearest]?.words ?? "", role: "guide", data: { "data-guide-label": "" } }
            : null;
  const disc = pressAt === null ? null : loupeDisc(pressAt, box, inset);
  const kept: Box[] =
    disc === null
      ? []
      : [
          [
            disc.cx - disc.r,
            disc.cy - disc.r - (disc.captionAbove ? LOUPE.caption : 0),
            2 * disc.r,
            2 * disc.r + LOUPE.caption,
          ],
        ];
  // the chips' room: the canvas less its bars and panel; the mirror's chips first, the gap labels clear of them
  const room: Box = [inset.left, inset.top, box[0] - inset.left - inset.right, box[1] - inset.top - inset.bottom];
  const avoid = mirrorDrawn === null && gaps.length === 0 && radiusNow === null ? [] : labelAvoid();
  const mirrored = mirrorChips(mirrorDrawn, onScreen, avoid, kept, room, bigMarks ? FINGER_CLEAR_PX : MOUSE_CLEAR_PX);
  const labelled = gaps.length === 0 ? [] : labelsAt(gaps, avoid, [...kept, ...mirrored.map((c) => c.box)], box);
  return (
    <>
      <div
        ref={area}
        role="application"
        aria-label={name}
        aria-roledescription="canvas"
        aria-description="With a shape selected, Tab moves between shapes. Escape deselects; Tab then leaves the canvas."
        tabIndex={0}
        data-ground={ground}
        data-zoom={v.fit ? "fit" : v.zoom.toFixed(3)}
        data-tool={TOOL_WORD[tool] ?? tool}
        {...(ground === "checker" ? {} : { "data-mode": ground })}
        className={cn(
          "group absolute inset-0 touch-none overflow-hidden outline-none select-none",
          ground === "checker" ? styles.checker : "bg-stage",
          grabbing ? "cursor-grabbing" : space || tool === "hand" ? "cursor-grab" : "cursor-default",
        )}
        style={cursor === null ? undefined : { cursor }}
        onMouseDown={(e) => {
          // a middle press pans here: never the browser's own scrolling
          if (e.button === 1) e.preventDefault();
        }}
        onPointerDown={(e) => {
          if (e.pointerType === "touch") {
            fingers.current.set(e.pointerId, clientOf(e));
            if (fingers.current.size === 1) beforeFingers.current = session.getState().selection;
            if (fingers.current.size === 2) {
              // a second finger: the gesture is the canvas's (the first press and its selection dropped)
              const p = press.current;
              if (p !== null) pressEnded({ ...snapOf(e), id: p.id }, "cancel");
              if (beforeFingers.current !== null) session.getState().select(beforeFingers.current);
              pinch.current = spreadOf(fingers.current);
              return;
            }
            if (fingers.current.size > 2) return;
          }
          settle();
          if (e.button === 1 || (e.button === 0 && (space || (tool === "hand" && machine === undefined)))) {
            e.preventDefault();
            e.currentTarget.setPointerCapture(e.pointerId);
            holdRoom({ box, inset, loose });
            drag.current = { id: e.pointerId, at: clientOf(e) };
            setGrabbing(true);
            hoverTo(null);
            return;
          }
          if (e.button !== 0) return;
          // no text selection started by a drag; the canvas takes the focus itself
          e.preventDefault();
          if (document.activeElement !== e.currentTarget) e.currentTarget.focus({ preventScroll: true });
          e.currentTarget.setPointerCapture(e.pointerId);
          holdRoom({ box, inset, loose });
          const s = snapOf(e);
          const c = current();
          if (c === null) return;
          const p = toPicture(c.v, local(s.client), c.box);
          const taken = tool === "hand" ? undefined : pick(pickOf(c.st, c.v.zoom, s.kind), p);
          loupe.down(e.pointerType, local(s.client), placesPoint(c.st, c.v.zoom, p, taken));
          const clicks = clicksOf(s, taken ?? null);
          const drawn = taken === undefined ? undefined : shapes.find((x) => sameShape(x.ref, taken));
          setHeld(drawn !== undefined && PRESSED.includes(drawn.ref.kind) && holds(drawn, p) ? drawn.ref : null);
          setFinger(e.pointerType === "touch");
          press.current = { id: e.pointerId, at: s.client, kind: s.kind, shape: taken ?? null, moved: false };
          if (machine !== undefined) {
            session.getState().setGesture(true);
            pointerTo(machine, s, "down", clicks);
          }
        }}
        onPointerMove={(e) => {
          if (e.pointerType === "touch" && fingers.current.has(e.pointerId)) {
            fingers.current.set(e.pointerId, clientOf(e));
            const was = pinch.current;
            const el = area.current;
            if (was !== null && el !== null) {
              const now2 = spreadOf(fingers.current);
              pan([now2.mid[0] - was.mid[0], now2.mid[1] - was.mid[1]]);
              if (was.spread > 0 && now2.spread > 0) zoomTo(now2.spread / was.spread, local(now2.mid));
              pinch.current = now2;
              return;
            }
          }
          pointerAt.current = local(clientOf(e));
          loupe.move(pointerAt.current);
          readout.current?.(readoutWords(toPicture(v, pointerAt.current, box), mmPerPx(view)));
          queue(snapOf(e));
        }}
        onPointerUp={(e) => {
          loupe.end();
          fingers.current.delete(e.pointerId);
          if (pinch.current !== null) {
            if (fingers.current.size < 2) pinch.current = null;
            freeRoom();
            return;
          }
          settle();
          if (drag.current?.id === e.pointerId) {
            drag.current = null;
            setGrabbing(false);
            freeRoom();
            return;
          }
          if (press.current?.id === e.pointerId) pressEnded(snapOf(e), "up");
          freeRoom();
        }}
        onPointerCancel={(e) => {
          loupe.end();
          fingers.current.delete(e.pointerId);
          if (fingers.current.size < 2) pinch.current = null;
          settle();
          drag.current = null;
          setGrabbing(false);
          if (press.current?.id === e.pointerId) pressEnded(snapOf(e), "cancel");
          freeRoom();
        }}
        onLostPointerCapture={(e) => {
          loupe.end();
          // a capture lost before the release: the gesture is cancelled
          if (drag.current?.id === e.pointerId) {
            drag.current = null;
            setGrabbing(false);
          }
          if (press.current?.id === e.pointerId) {
            settle();
            pressEnded(snapOf(e), "cancel");
          }
          freeRoom();
        }}
        onPointerLeave={() => {
          if (press.current === null) frames.current.pending = null;
          pointerAt.current = null;
          readout.current?.("");
          hoverTo(null);
          session.getState().setHint(null);
        }}
        onBlur={() => {
          setSpace(false);
        }}
      >
        {/* the marks keep their colours under forced colours: their shapes and fills carry the meaning */}
        <MarkScale value={bigMarks ? FINGER_SCALE : 1}>
          <svg ref={drawing} className="absolute inset-0 size-full forced-color-adjust-none" aria-hidden="true">
            <g transform={transformOf(v, box)} id={drawnId}>
              {url === undefined || lost === file ? null : (
                <image
                  href={url}
                  width={pw}
                  height={ph}
                  preserveAspectRatio="none"
                  style={{ imageRendering: raster && v.zoom >= PIXELATED_FROM ? "pixelated" : "auto" }}
                  data-picture={raster ? "photo" : "drawing"}
                  onError={() => {
                    setLost(file);
                  }}
                />
              )}
              {raster ? (
                <PixelGrid
                  zoom={v.zoom}
                  shown={[...toPicture(v, [0, 0], box), ...toPicture(v, box, box)]}
                  size={[pw, ph]}
                />
              ) : null}
              {shapes.map((s) => (
                <Shape key={refId(s.ref)} id={refId(s.ref)} name={nameOf(view, s.ref)} d={dataOf(s)} layer={s.layer} />
              ))}
              <FindingRings shapes={shapes} />
              {heldShape !== undefined ? (
                <path
                  d={heldShape.d}
                  className={styles.held}
                  vectorEffect="non-scaling-stroke"
                  data-preview="held"
                  data-preview-of={refId(heldShape.ref)}
                />
              ) : hovered !== undefined ? (
                <path
                  d={dataOf(hovered)}
                  fillRule="evenodd"
                  className={hovered.ref.kind === "frame" ? styles.hoverEdge : styles.hover}
                  vectorEffect="non-scaling-stroke"
                  data-preview="hover"
                  data-preview-of={refId(hovered.ref)}
                />
              ) : null}
            </g>
            {/* the marks in their own group: the loupe magnifies the picture and outlines, not these */}
            <g transform={transformOf(v, box)}>
              <MirrorMarks drawn={mirrorDrawn} zoom={v.zoom} />
              {marks.tool === tool && marks.marquee !== null ? (
                <CasedPath
                  d={boxPath(marks.marquee)}
                  role="point"
                  fill="fill-selection"
                  width={1}
                  data={{ "data-marquee": "" }}
                />
              ) : null}
              <DrawingMarks preview={marks.tool === tool ? marks.preview : null} zoom={v.zoom} />
              <Ghosts ghosts={marks.tool === tool ? marks.ghost : null} />
              <ReachRing ring={marks.tool === tool ? marks.reachRing : null} />
              {marks.tool === tool
                ? marks.guides.map((g, i) =>
                    g.kind === "line" ? (
                      <CasedLine
                        key={`guide-${String(i)}`}
                        a={g.from}
                        b={g.to}
                        role="guide"
                        width={1}
                        dash="6 4"
                        data={{ "data-guide": "line" }}
                      />
                    ) : (
                      <Mark
                        key={`guide-${String(i)}`}
                        kind="target"
                        at={g.at}
                        k={k}
                        on
                        data={{ "data-guide": "target" }}
                      />
                    ),
                  )
                : null}
              {shapes
                .filter((s) => selection.shapes.some((r) => sameShape(r, s.ref)))
                .map((s) => (
                  <g key={refId(s.ref)}>
                    <CasedPath
                      d={s.d}
                      role="point"
                      width={SELECTED_WIDTH}
                      data={{ "data-selected": refId(s.ref) }}
                      casingData={{ "data-selected-halo": refId(s.ref) }}
                    />
                  </g>
                ))}
              <TransformHandles
                handles={handlesOn ? transformHandlesOf(doc, selection.shapes, v.zoom) : []}
                group={selection.shapes.length > 1}
                zoom={v.zoom}
              />
              {shapes
                .filter(
                  (s) =>
                    (tool === "points" && selection.shapes.some((r) => sameShape(r, s.ref))) ||
                    selection.nodes.some((n) => sameShape(n.shape, s.ref)),
                )
                .map((s) => (
                  // handles only near the selected points (the points tool takes only these)
                  <g key={`handles-${refId(s.ref)}`} data-handles={refId(s.ref)}>
                    {[{ o: s.outline, hole: false }, ...(s.hole === undefined ? [] : [{ o: s.hole, hole: true }])].map(
                      ({ o, hole }) => (
                        <OutlineMarks
                          key={hole ? "hole" : "outline"}
                          outline={o}
                          show={{
                            zoom: v.zoom,
                            selected: selection.nodes
                              .filter((n) => sameShape(n.shape, s.ref) && (n.hole === true) === hole)
                              .map((n) => n.handle),
                            controls: tool === "points",
                            finger: bigMarks,
                          }}
                          prefix={hole ? "hole-" : ""}
                        />
                      ),
                    )}
                  </g>
                ))}
              {hoveredSide === undefined ? null : (
                <HoverSpot
                  d={hoveredSide.d}
                  at={hoveredSide.at}
                  k={k}
                  data={{ "data-preview": "hover", "data-preview-of": hoveredSide.of }}
                />
              )}
              {hoveredPoint === undefined ? null : (
                <HoverRing
                  at={hoveredPoint.at}
                  k={k}
                  kind={hoveredPoint.kind}
                  data={{ "data-preview": "hover", "data-preview-of": hoveredPoint.of }}
                />
              )}
            </g>
          </svg>
        </MarkScale>
        <MirrorChips chips={mirrored} />
        {caption?.role === "control" ? null : (
          <RadiusReadout
            readout={radiusNow}
            toScreen={onScreen}
            finger={finger}
            avoid={avoid}
            boxes={[...kept, ...mirrored.map((c) => c.box)]}
            room={room}
          />
        )}
        {sizeChip === null || caption?.role === "point" ? null : (
          <CanvasChip at={sizeChip.at} role="point" place="below" data={{ "data-drawing-size": "" }}>
            {sizeChip.words}
          </CanvasChip>
        )}
        {gaps.map((g, i) => {
          const at = labelled[i];
          // the gap the loupe's caption reads is not said twice
          if (at == null || (caption?.role === "guide" && i === nearest)) return null;
          return (
            <CanvasChip key={`label-${String(i)}`} at={at} role="guide" data={{ "data-guide-label": "" }}>
              {g.words}
            </CanvasChip>
          );
        })}
        <FindingBadges shapes={shapes} v={v} box={box} onShow={showFinding} />
        <Loupe at={loupe.at} box={box} inset={inset} source={drawnId} caption={caption} />
        {url === undefined || lost === file ? (
          <p className="absolute inset-x-0 top-3 text-center text-note text-muted-foreground">
            {file === "" ? "This view names no picture." : `Its picture (${file}) did not load.`}
          </p>
        ) : null}
        {/* the canvas's focus, over the drawing: the one focus ring, inside its edge */}
        <span
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 hidden outline-(length:--focus-width) outline-offset-(--focus-offset-inset) outline-ring outline-solid group-focus-visible:block"
          data-canvas-focus=""
        />
      </div>
      {/* the strip and the bar in one row, clear of a side panel shown over the canvas */}
      <div
        className="pointer-events-none absolute top-3 flex items-start gap-2"
        style={{ left: 12 + overPanel.left, right: 12 + overPanel.right }}
      >
        <ToolStrip readOnly={readOnly} />
        {readOnly ? null : <SnapMirrorBar />}
      </div>
      {/* laid by the bars' edges: the room it leaves below it is not where it stands */}
      <FindingsDrawer onShow={showFinding} inset={edges} />
      {measured === null ? null : (
        <ScaleDialog
          key={measured.n}
          px={measured.px}
          onClose={() => {
            setMeasured(null);
          }}
        />
      )}
      <span className="sr-only" aria-live="polite">
        {said}
      </span>
      <CanvasFoot
        start={readOnly ? null : <PlacingChip onSkip={skipRow} />}
        // from the strip's edge (its inset and gap), so the foot never stands under the strip, to a side panel shown
        // over the canvas
        left={Math.max(12, inset.left + 4)}
        right={12 + overPanel.right}
        v={v}
        onZoom={(factor) => {
          zoomTo(factor);
        }}
        onFit={fit}
        onStep={readOnly ? undefined : stepPoint}
      />
    </>
  );
}

function dataOf(s: Drawn): string {
  return s.holeD === undefined ? s.d : `${s.d} ${s.holeD}`;
}

/** A shape in its layer's look, its line the same width at every zoom; drawn again only where its outline or layer
 *  changed. */
const Shape = memo(function Shape({ id, name, d, layer }: { id: string; name: string; d: string; layer: Layer }) {
  const look = LOOK[layer];
  return (
    <CasedPath
      d={d}
      fill={look.fill}
      fillRule="evenodd"
      className={look.line}
      width={LAYER_WIDTH}
      dash={look.dash}
      data={{ "data-shape": id, "data-name": name }}
    />
  );
});

/** A shape's name as the phone has it, which the tests find shapes by (a cap's keys joined by `_`; the frame and a
 *  hole by kind). */
function nameOf(v: Skin5View, r: Pick<ShapeRef, "kind" | "index">): string {
  if (r.kind === "frame") return "frame";
  if (r.kind === "hole") return `hole-${String(r.index + 1)}`;
  const item = SHAPE_LISTS[r.kind].items(v)?.[r.index];
  return (item === undefined ? undefined : listedName(r.kind, item)) ?? (r.kind === "screen" ? "main" : "");
}

/** A tool's output while the row is redrawn (`Placing.redraw`): the drawn outline is written into the row's shape
 *  and the shape just placed is removed, so the row keeps its place; the step is "redraw key 5". */
function redrawn(st: SessionState, out: ToolOut<unknown>): ToolOut<unknown> {
  const again = st.placing?.redraw;
  if (again === undefined || out.placed === undefined || out.doc === undefined) return out;
  const o = outlineOf(out.doc, out.placed);
  if (o === undefined) return out;
  const hole = out.placed.kind === "cap" ? outlineOf(out.doc, out.placed, true) : undefined;
  const written = withOutline(withoutShape(out.doc, out.placed), again, o);
  const doc = hole === undefined ? written : withOutline(written, again, hole, true);
  const label = (out.step?.label ?? "draw").replace(/^draw /, "redraw ");
  return {
    ...out,
    doc,
    placed: again,
    selection: { shapes: [again], nodes: [] },
    step: { ...out.step, label },
  };
}

/** The tools whose drag places a point from its press: the loupe shows for them. */
const DRAWS: ReadonlySet<ToolId> = new Set<ToolId>(["pen", "rect", "rounded", "ellipse", "screen", "frame", "scale"]);

/** The tools that draw a box or an ellipse: its size is shown under it while it is drawn. */
const SIZED: ReadonlySet<ToolId> = new Set<ToolId>(["rect", "rounded", "ellipse", "screen", "frame"]);

/** How far a chip keeps from a mark beyond its own edge, screen pixels (mouse, finger). */
const MOUSE_CLEAR_PX = 8;
const FINGER_CLEAR_PX = 11;

/** How far under a box being drawn its size stands, screen pixels. */
const SIZE_GAP_PX = 6;

/** How long the chain's next row waits before the view goes to it, milliseconds: a double click's time, so a closing
 *  click is never taken on a moved view. */
const CHAIN_FRAME_MS = 400;

/** A group of the checklist in words, as the chain through it ends ("All keys placed"). */
const ALL_PLACED: Readonly<Record<ShapeKind, string>> = {
  frame: "frames",
  screen: "displays",
  key: "keys",
  cap: "caps",
  light: "lights",
  move: "moves",
  hole: "holes",
};

/** The tool in hand as a page's tests name it (`data-tool`): both boxes a Box. */
const TOOL_WORD: Partial<Record<ToolId, string>> = { rect: "box", rounded: "box" };
