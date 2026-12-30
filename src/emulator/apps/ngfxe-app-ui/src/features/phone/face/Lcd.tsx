// SPDX-License-Identifier: MPL-2.0
// The phone's screen: the core's canvas at an integer scale in device pixels (`scale` per phone pixel,
// nearest-neighbour, the box nudged onto the device-pixel grid so it stays crisp at any zoom), filtered where the
// phone is drawn smaller than its pixels so that none is left out, dimmed as its light fades (by the core, or by a
// veil over the mock's picture; either way screenshots stay exact). A colour display's canvas holds the display's own
// pixels, which the browser enlarges; the core draws it at the scale only where it is filtered (`setFiltered`). And a
// second placement of that display (`ScreenCopy`, the same display in another view): a copy of the one canvas at the
// scene's physical scale, at a steady 25 copies a second while the machine runs. A monochrome display's canvas holds
// its glass round the cells too (`Round`), past the screen's box: as much of it shows as the phone's window leaves.

import { useLayoutEffect, useRef, type CSSProperties } from "react";

import { laidBoxOf } from "@ngfxe/ui-kit/frame";

import type { Face } from "../../../core/types";
import { cssOf } from "../../../model/lights/glass";
import { glassMargin, glassOf, glassRound, turnedSides, type Sides } from "../../../model/skin/layout";
import { useApp } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import styles from "./Face.module.css";

/** A monochrome display's glass round its cells, device pixels: how much of it the canvas holds on every side
 *  (`glassMargin`), how much of that shows on each of the display's own sides, unturned, and its corners' radius, and
 *  its colour with the light off (CSS), there until the core has drawn. */
export interface Round {
  margin: number;
  shown: Sides;
  radius: number;
  ground: string;
}

/** The glass round the cells of the phone's main display at `scale`, `shown` device pixels of it to be seen on its sides
 *  (default: all there is), its corners `radius` round; null for a colour display. */
export function roundOf(face: Face, scale: number, shown?: Sides, radius = 0): Round | null {
  const glass = glassOf(face);
  if (glass === null) return null;
  const margin = glassMargin(face, scale);
  return { margin, shown: shown ?? [margin, margin, margin, margin], radius, ground: cssOf(glass.ground) };
}

/** The glass round the cells where a picture of the phone shows the screen, `scale` device pixels a cell: all of it
 *  `beneath` a picture cut through there, whose window ends it; over another picture as far as in the phone's own
 *  window (`glassRound`), its corners a cell round. */
export function roundInPicture(face: Face, scale: number, beneath: boolean): Round | null {
  return beneath ? roundOf(face, scale) : roundOf(face, scale, glassRound(face, scale), scale);
}

interface LcdProps {
  /** The screen's size, device pixels. */
  widthPx: number;
  heightPx: number;
  dpr: number;
  /** The light's factor, 40..100 (`dimFactor`). */
  dim: number;
  /** Placed at this offset in its parent (the picture's display), CSS pixels; else in the flow. */
  at?: { left: number; top: number };
  /** Laid on the device-pixel grid itself (default); false where its parent is (the picture's box). */
  snap?: boolean;
  /** How far the display's picture is turned clockwise where the view shows it turned (a phone photographed on its
   *  side): 0 (default), 90, 180 or 270; the box `widthPx × heightPx` is its turned size. */
  rotate?: number;
  /** A monochrome display's glass round its cells (`roundOf`); null (default) for a colour display. */
  round?: Round | null;
  /** Beneath the phone's picture, whose window shows it, rather than over it (default). */
  beneath?: boolean;
  /** Without the box's own black behind the canvas: a colour display in a picture cut through there. Where the box's
   *  edge covers part of a device pixel that the canvas, laid on whole ones, leaves out, the picture's casing beneath
   *  shows (`behindCut`), not a pixel half black. */
  clear?: boolean;
}

/** The canvas's placement in its box turned by `rotate` (CSS pixels of a `w × h` box): its size and transform; none
 *  unturned (the canvas fills the box). */
export function turned(rotate: number, w: number, h: number): Record<string, string> | null {
  if (rotate === 90) return turnedBy(h, w, `translate(${String(w)}px, 0) rotate(90deg)`);
  if (rotate === 180) return turnedBy(w, h, `translate(${String(w)}px, ${String(h)}px) rotate(180deg)`);
  if (rotate === 270) return turnedBy(h, w, `translate(0, ${String(h)}px) rotate(270deg)`);
  return null;
}

function turnedBy(w: number, h: number, transform: string): Record<string, string> {
  return {
    position: "absolute",
    left: "0",
    top: "0",
    width: `${String(w)}px`,
    height: `${String(h)}px`,
    transformOrigin: "0 0",
    transform,
  };
}

/** The canvas's placement in its box of `w × h` CSS pixels where it is turned, or `margin` CSS pixels larger than the
 *  box on every side; none where it fills the box as it is. */
export function placed(rotate: number, w: number, h: number, margin: number): Record<string, string> | null {
  if (margin === 0) return turned(rotate, w, h);
  const [across, down] = [w + 2 * margin, h + 2 * margin];
  const own = turned(rotate, across, down) ?? {
    position: "absolute",
    width: `${String(across)}px`,
    height: `${String(down)}px`,
  };
  return { ...own, left: `${String(-margin)}px`, top: `${String(-margin)}px` };
}

/** The screen's box, its display turned by `rotate`, where its glass goes on round the cells: as much of it shows as
 *  `round` says, in the glass's colour until the core has drawn. */
export function roundStyle(round: Round, dpr: number, rotate = 0): CSSProperties {
  const [left, top, right, bottom] = turnedSides(round.shown, rotate);
  const past = [top, right, bottom, left].map((px) => `${String(-px / dpr)}px`).join(" ");
  const corners = round.radius > 0 ? ` round ${String(round.radius / dpr)}px` : "";
  return {
    overflow: "visible",
    clipPath: `inset(${past}${corners})`,
    backgroundColor: round.ground,
    boxShadow: `0 0 0 ${String(round.margin / dpr)}px ${round.ground}`,
  };
}

/** Whether a screen laid out at `dpr` device pixels a CSS pixel is drawn smaller than its pixels: the phone is laid out
 *  finer than the window's own ratio, as one too large for the stage even at scale 1 is. Nearest to nearest would then
 *  leave rows and columns of the phone's out. */
export function shownSmaller(dpr: number, windowDpr = window.devicePixelRatio): boolean {
  return dpr > windowDpr + 1e-6;
}

/** Moves an element by less than a device pixel so its top-left corner lands on the device-pixel grid. */
function snapToDevicePixels(el: HTMLElement, dpr: number): void {
  el.style.translate = "";
  const r = laidBoxOf(el);
  const dx = (Math.round(r.left * dpr) - r.left * dpr) / dpr;
  const dy = (Math.round(r.top * dpr) - r.top * dpr) / dpr;
  if (Math.abs(dx) > 1e-4 || Math.abs(dy) > 1e-4) el.style.translate = `${dx}px ${dy}px`;
}

export function Lcd({
  widthPx,
  heightPx,
  dpr,
  dim,
  at,
  snap: ownSnap = true,
  rotate = 0,
  round = null,
  beneath = false,
  clear = false,
}: LcdProps) {
  const { canvas, setFiltered } = usePhoneUi();
  // a core that dims the screen itself (the machine's) needs no veil; the mock draws it undimmed
  const coreDims = useApp((s) => s.info?.dims === true);
  const host = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    if (canvas.parentElement !== el) el.prepend(canvas);
  }, [canvas]);

  // a turned display: the canvas turned in the box, a quarter turn keeping its pixels on the box's grid; a monochrome
  // one's canvas past the box by its margin; its style given back as it leaves (the canvas moves between the phone's
  // drawings)
  const margin = round?.margin ?? 0;
  useLayoutEffect(() => {
    const t = placed(rotate, widthPx / dpr, heightPx / dpr, margin / dpr);
    if (t === null) return;
    Object.assign(canvas.style, t);
    return () => {
      for (const k of Object.keys(t)) canvas.style.removeProperty(k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`));
    };
  }, [canvas, rotate, widthPx, heightPx, dpr, margin]);

  // drawn smaller than its pixels: filtered, its style given back as it leaves
  const smaller = shownSmaller(dpr);
  useLayoutEffect(() => {
    setFiltered(smaller);
    if (!smaller) return;
    canvas.style.setProperty("image-rendering", "auto");
    return () => {
      canvas.style.removeProperty("image-rendering");
    };
  }, [canvas, smaller, setFiltered]);

  useLayoutEffect(() => {
    const el = host.current;
    if (!el || !ownSnap) return;
    const snap = () => {
      snapToDevicePixels(el, dpr);
    };
    snap();
    const stage = el.closest("[data-phone-scroll]");
    window.addEventListener("resize", snap);
    stage?.addEventListener("scroll", snap, { passive: true });
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(snap) : undefined;
    if (stage) ro?.observe(stage);
    return () => {
      window.removeEventListener("resize", snap);
      stage?.removeEventListener("scroll", snap);
      ro?.disconnect();
      el.style.translate = "";
    };
  }, [dpr, widthPx, heightPx, at?.left, at?.top, ownSnap]);

  const veil = coreDims ? 0 : (100 - dim) / 100;
  return (
    <div
      ref={host}
      className={at ? styles.lcdPlaced : styles.lcd}
      style={{
        width: `${widthPx / dpr}px`,
        height: `${heightPx / dpr}px`,
        ...(at ? { left: `${at.left}px`, top: `${at.top}px` } : {}),
        ...(round === null ? {} : roundStyle(round, dpr, rotate)),
        ...(beneath ? { zIndex: 0 } : {}),
        ...(clear ? { backgroundColor: "transparent" } : {}),
      }}
      data-lcd=""
    >
      <div className={styles.veil} style={{ opacity: veil }} aria-hidden="true" />
    </div>
  );
}
