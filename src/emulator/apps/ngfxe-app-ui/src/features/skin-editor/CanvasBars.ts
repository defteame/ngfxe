// SPDX-License-Identifier: MPL-2.0
// What the canvas's bars share: the strip's tools, the snapping's words, the grounds, and how much of the canvas the
// bars cover (`useBarsInset`), so fits and framings use the room they leave. Each bar has its own file.

import {
  BrushIcon,
  CircleIcon,
  FrameIcon,
  HandIcon,
  MonitorIcon,
  MousePointer2Icon,
  PenToolIcon,
  RulerIcon,
  SplineIcon,
  SquareIcon,
  SquircleIcon,
  type LucideIcon,
} from "lucide-react";
import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import type { ToolId } from "../../model/skin-edit/tools/tool";
import type { Ground, Session } from "./session";
import { NO_INSET, type Inset, type Loose } from "./viewport";

/** A tool of the strip: its id, its letter (taken anywhere in the editor but a field), its words and icon. */
export interface StripTool {
  readonly id: ToolId;
  readonly letter?: string;
  readonly words: string;
  readonly Icon: LucideIcon;
}

/** The strip's tools in order: Select, Points, Reshape; Pen, Box, Rounded box, Ellipse (they draw the row being
 *  placed: `model/skin-edit/place.ts`); Frame and Scale, used once; Hand. Read-only: Select and Hand alone. */
export const TOOLS: readonly StripTool[] = [
  { id: "select", letter: "V", words: "Select", Icon: MousePointer2Icon },
  { id: "points", letter: "A", words: "Points", Icon: SplineIcon },
  { id: "reshape", letter: "W", words: "Reshape", Icon: BrushIcon },
  { id: "pen", letter: "P", words: "Pen", Icon: PenToolIcon },
  { id: "rect", letter: "R", words: "Box", Icon: SquareIcon },
  { id: "rounded", letter: "U", words: "Rounded box", Icon: SquircleIcon },
  { id: "ellipse", letter: "E", words: "Ellipse", Icon: CircleIcon },
  { id: "frame", words: "Frame", Icon: FrameIcon },
  { id: "scale", words: "Scale", Icon: RulerIcon },
  { id: "hand", letter: "H", words: "Hand", Icon: HandIcon },
];

/** The tools a row arms that the strip lacks (the Screen tool), shown after the strip's while in hand. */
export const ROW_TOOLS: readonly StripTool[] = [{ id: "screen", words: "Screen", Icon: MonitorIcon }];

/** How snapping is held off, as the snapping's menu says it. */
export const SNAP_OFF_WORDS = "Hold Ctrl (⌘ on a Mac) while dragging to skip snapping.";

/** The grounds, in the menu's order, with their words. */
export const GROUNDS: readonly { ground: Ground; words: string }[] = [
  { ground: "checker", words: "Checkerboard" },
  { ground: "light", words: "Stage, light" },
  { ground: "dark", words: "Stage, dark" },
];

/** The gap between a bar and what the canvas fits beside it, screen pixels (the fit's margin is inside it). */
const BAR_GAP = 4;

/** No bars measured yet: no room taken, nothing floating. */
const NO_LOOSE: Loose = { inset: NO_INSET, floats: [] };

/** What the bars over the canvas cover at its edges, measured on layout and resize, for a render (`inset`) and a
 *  listener (`insetRef`); `over`: what a side panel over the canvas covers; `edges`: the bars' edges before a short
 *  bar's room is chosen, where that bar lays itself (the drawer below the top bar, not below itself). A bar at the right that stops short of the
 *  canvas's foot (the findings' drawer) leaves the room beside it or the room below it, whichever holds a frame of
 *  `aspect` (its width over its height) the larger; without one, the room beside it. The choice is made as the bar
 *  comes and as the canvas changes size, and kept while the bar stays (its own height changing as its words do).
 *  `loose`: the room without the bars at the foot, and what each of their parts covers (the zoom's cluster in its
 *  corner), for a fit that keeps clear of them only where they would cover the frame (`./viewport.ts`'s `fitClear`). */
export function useBarsInset(
  area: RefObject<HTMLElement | null>,
  panelsOver?: unknown,
  aspect: number | null = null,
): {
  inset: Inset;
  insetRef: RefObject<Inset>;
  over: { readonly left: number; readonly right: number };
  edges: Inset;
  loose: Loose;
  looseRef: RefObject<Loose>;
} {
  const [inset, setInset] = useState<Inset>(NO_INSET);
  const [loose, setLoose] = useState<Loose>(NO_LOOSE);
  const looseRef = useRef<Loose>(NO_LOOSE);
  const [edges, setEdges] = useState<Inset>(NO_INSET);
  const insetRef = useRef<Inset>(NO_INSET);
  const [over, setOver] = useState<{ left: number; right: number }>({ left: 0, right: 0 });
  // a short bar's choice (below it, or beside it) and the canvas's size it was made at
  const chosen = useRef<{ bar: HTMLElement; size: string; below: boolean } | null>(null);
  useLayoutEffect(() => {
    const el = area.current;
    const box = el?.parentElement ?? null;
    if (el === null || box === null) return undefined;
    const bars = () => [...box.querySelectorAll<HTMLElement>("[data-canvas-bar]")];
    // a side panel shown over the canvas from its rail (`./Panels.tsx`): what it covers of the canvas's edge too
    const editor = el.closest("[data-skin-editing]") ?? el.ownerDocument;
    const overs = () => [...editor.querySelectorAll<HTMLElement>("[data-panel-over]")];
    const measure = () => {
      const r = el.getBoundingClientRect();
      let [left, top, right, bottom] = [0, 0, 0, 0];
      // the right bars that stop short of the foot: what each covers beside it and above its own foot
      const short: { bar: HTMLElement; beside: number; below: number }[] = [];
      // the foot's bars apart: their band, and each part of them (the room a fit may take beside a corner's cluster)
      let foot = 0;
      const floats: [number, number, number, number][] = [];
      for (const b of bars()) {
        const q = b.getBoundingClientRect();
        if (q.width === 0 || q.height === 0) continue;
        if (b.dataset.canvasBar === "bottom") {
          foot = Math.max(foot, r.bottom - q.top + BAR_GAP);
          for (const part of b.children) {
            const p = part.getBoundingClientRect();
            if (p.width > 0 && p.height > 0) floats.push([p.left - r.left, p.top - r.top, p.width, p.height]);
          }
          continue;
        }
        if (b.dataset.canvasBar === "left") left = Math.max(left, q.right - r.left + BAR_GAP);
        else if (b.dataset.canvasBar === "top") top = Math.max(top, q.bottom - r.top + BAR_GAP);
        else if (b.dataset.canvasBar === "bottom") bottom = Math.max(bottom, r.bottom - q.top + BAR_GAP);
        else if (b.dataset.canvasBar === "right") {
          const beside = r.right - q.left + BAR_GAP;
          if (aspect !== null && aspect > 0 && q.bottom < r.bottom) {
            short.push({ bar: b, beside, below: q.bottom - r.top + BAR_GAP });
          } else {
            right = Math.max(right, beside);
          }
        }
      }
      let [overLeft, overRight] = [0, 0];
      for (const p of overs()) {
        const q = p.getBoundingClientRect();
        if (q.width === 0 || q.right <= r.left || q.left >= r.right) continue;
        if (p.dataset.panelOver === "left") overLeft = q.right - r.left;
        else overRight = r.right - q.left;
      }
      left = Math.max(left, overLeft === 0 ? 0 : overLeft + BAR_GAP);
      right = Math.max(right, overRight === 0 ? 0 : overRight + BAR_GAP);
      // the foot's band in the room as ever; the loose room without it
      const footless = bottom;
      bottom = Math.max(bottom, foot);
      // a short right bar: the frame fitted beside it or below it, whichever fits it the larger (a tall frame in a
      // narrow canvas goes below the drawer, not into a strip beside it)
      const [eLeft, eTop, eRight, eBottom] = [left, top, right, bottom];
      setEdges((e) =>
        e.left === eLeft && e.top === eTop && e.right === eRight && e.bottom === eBottom
          ? e
          : { left: eLeft, top: eTop, right: eRight, bottom: eBottom },
      );
      const fits = (w: number, h: number) => Math.min(w / (aspect ?? 1), h);
      const size = `${String(r.width)} ${String(r.height)}`;
      if (!short.some((s) => s.bar === chosen.current?.bar)) chosen.current = null;
      for (const s of short) {
        const kept = chosen.current;
        const besideFit = fits(r.width - left - Math.max(right, s.beside), r.height - top - bottom);
        const belowFit = fits(r.width - left - right, r.height - Math.max(top, s.below) - bottom);
        const below = kept?.bar === s.bar && kept.size === size ? kept.below : belowFit > besideFit;
        chosen.current = { bar: s.bar, size, below };
        if (below) top = Math.max(top, s.below);
        else right = Math.max(right, s.beside);
      }
      setOver((o) => (o.left === overLeft && o.right === overRight ? o : { left: overLeft, right: overRight }));
      const nowLoose: Loose = { inset: { left, top, right, bottom: footless }, floats };
      if (JSON.stringify(nowLoose) !== JSON.stringify(looseRef.current)) {
        looseRef.current = nowLoose;
        setLoose(nowLoose);
      }
      const was = insetRef.current;
      if (was.left === left && was.top === top && was.right === right && was.bottom === bottom) return;
      insetRef.current = { left, top, right, bottom };
      setInset(insetRef.current);
    };
    measure();
    if (typeof ResizeObserver !== "function") return undefined;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    for (const b of bars()) ro.observe(b);
    for (const p of overs()) ro.observe(p);
    // a bar that comes and goes (the findings' drawer): measured, and watched, as it comes
    const mo = new MutationObserver(() => {
      for (const b of bars()) ro.observe(b);
      measure();
    });
    mo.observe(box, { childList: true });
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
    // measured again as a panel is shown over the canvas or closed (`panelsOver`), or the frame changes its shape
  }, [area, panelsOver, aspect]);
  return { inset, insetRef, over, edges, loose, looseRef };
}

const readouts = new WeakMap<Session, RefObject<((words: string) => void) | null>>();

/** Where the canvas writes the pointer's readout in the session `s` (`./Readout.tsx`, in the editor's status line):
 *  this page's alone, made on first use. */
export function readoutOf(s: Session): RefObject<((words: string) => void) | null> {
  let r = readouts.get(s);
  if (r === undefined) {
    r = { current: null };
    readouts.set(s, r);
  }
  return r;
}
