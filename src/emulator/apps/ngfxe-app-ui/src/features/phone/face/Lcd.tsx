// SPDX-License-Identifier: MPL-2.0
// The phone's screen: the core's canvas at an integer scale in device pixels (`scale` per phone pixel,
// nearest-neighbour, the box nudged onto the device-pixel grid so it stays crisp at any zoom), filtered where the
// phone is drawn smaller than its pixels so that none is left out, dimmed as its light fades (by the core, or by a
// veil over the mock's picture; either way screenshots stay exact). And a second placement of that display
// (`ScreenCopy`, the same display in another view): a copy of the one canvas at the scene's physical scale, at a
// steady 25 copies a second while the machine runs.

import { useLayoutEffect, useRef } from "react";

import { useApp } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import styles from "./Face.module.css";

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

/** Whether a screen laid out at `dpr` device pixels a CSS pixel is drawn smaller than its pixels: the phone is laid out
 *  finer than the window's own ratio, as one too large for the stage even at scale 1 is. Nearest to nearest would then
 *  leave rows and columns of the phone's out. */
export function shownSmaller(dpr: number, windowDpr = window.devicePixelRatio): boolean {
  return dpr > windowDpr + 1e-6;
}

/** Moves an element by less than a device pixel so its top-left corner lands on the device-pixel grid. */
function snapToDevicePixels(el: HTMLElement, dpr: number): void {
  el.style.translate = "";
  const r = el.getBoundingClientRect();
  const dx = (Math.round(r.left * dpr) - r.left * dpr) / dpr;
  const dy = (Math.round(r.top * dpr) - r.top * dpr) / dpr;
  if (Math.abs(dx) > 1e-4 || Math.abs(dy) > 1e-4) el.style.translate = `${dx}px ${dy}px`;
}

export function Lcd({ widthPx, heightPx, dpr, dim, at, snap: ownSnap = true, rotate = 0 }: LcdProps) {
  const { canvas } = usePhoneUi();
  // a core that dims the screen itself (the machine's) needs no veil; the mock draws it undimmed
  const coreDims = useApp((s) => s.info?.dims === true);
  const host = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    if (canvas.parentElement !== el) el.prepend(canvas);
  }, [canvas]);

  // a turned display: the canvas turned in the box, a quarter turn keeping its pixels on the box's grid; its style
  // given back as it leaves (the canvas moves between the phone's drawings)
  useLayoutEffect(() => {
    const t = turned(rotate, widthPx / dpr, heightPx / dpr);
    if (t === null) return;
    Object.assign(canvas.style, t);
    return () => {
      for (const k of Object.keys(t)) canvas.style.removeProperty(k.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`));
    };
  }, [canvas, rotate, widthPx, heightPx, dpr]);

  // drawn smaller than its pixels: filtered, its style given back as it leaves
  const smaller = shownSmaller(dpr);
  useLayoutEffect(() => {
    if (!smaller) return;
    canvas.style.setProperty("image-rendering", "auto");
    return () => {
      canvas.style.removeProperty("image-rendering");
    };
  }, [canvas, smaller]);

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
      }}
      data-lcd=""
    >
      <div className={styles.veil} style={{ opacity: veil }} aria-hidden="true" />
    </div>
  );
}
