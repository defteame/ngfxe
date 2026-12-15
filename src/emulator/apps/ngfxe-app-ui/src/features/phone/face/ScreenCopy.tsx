// SPDX-License-Identifier: MPL-2.0
// A copy of the phone's screen: its canvas drawn again where another view shows the screen, 25 times a second while the
// machine runs. At a size that is no whole multiple of the screen's pixels it is drawn at the multiple above first,
// each pixel nearest to nearest, then fitted: as sharp as that size allows, every pixel alike (a filter alone blurred
// every edge; nearest alone made some pixels a device pixel wider than others). A monochrome display's canvas, its
// cells higher than wide and its glass round them, is fitted as it is, as much larger than the box as the screen's is.
// Its box is its canvas's size, so the canvas is shown pixel for pixel.

import { useEffect, useRef } from "react";

import { useApp } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import styles from "./Face.module.css";
import { placed, roundStyle, type Round } from "./Lcd";

interface ScreenCopyProps {
  /** Where it is drawn in its parent, CSS pixels. */
  box: { x: number; y: number; w: number; h: number };
  /** How far the display's picture is turned clockwise: 0, 90, 180 or 270. */
  rotate: number;
  dpr: number;
  /** The light's factor, 40..100 (`dimFactor`): a veil over the copy where the core does not dim the screen itself. */
  dim: number;
  /** The machine is paused: the copy is drawn once more, then left. */
  paused: boolean;
  /** The display's own size, pixels (unturned). */
  size: { w: number; h: number };
  /** A monochrome display's glass round its cells at the copy's own scale, and whether the copy lies beneath the
   *  phone's picture (`Lcd`'s). */
  round?: Round | null;
  beneath?: boolean;
}

/** How often a copy is drawn while the machine runs, ms: 25 a second. Not an animation-frame loop: the page is not told
 *  when the core draws, and a loop would draw at every display refresh (60 to 144 a second, or unbounded where the
 *  frame clock is not held: a loop took over half the main thread in a headless browser). */
const COPY_MS = 40;

/** The whole multiple a screen of `sw × sh` pixels is drawn at before it is fitted into `dw × dh` device pixels: the
 *  least that is at least as large, 1 where the copy is smaller than its pixels. */
export function fittedMultiple(sw: number, sh: number, dw: number, dh: number): number {
  const f = Math.max(dw / Math.max(sw, 1), dh / Math.max(sh, 1));
  return Math.max(1, Math.ceil(f - 1e-6));
}

/** A copy of the screen's canvas: one draw every COPY_MS (what the stage's pace counts), none while the page is hidden,
 *  once while paused. */
export function ScreenCopy({ box, rotate, dpr, dim, paused, size, round = null, beneath = false }: ScreenCopyProps) {
  const { canvas } = usePhoneUi();
  const coreDims = useApp((s) => s.info?.dims === true);
  const own = useRef<HTMLCanvasElement>(null);
  const w = Math.max(1, Math.round(box.w * dpr));
  const h = Math.max(1, Math.round(box.h * dpr));
  const glass = round !== null;
  // the glass round the copy's cells, device pixels: the same share of their width as round the screen's
  const m = round?.margin ?? 0;
  useEffect(() => {
    const c = own.current;
    const g = c?.getContext("2d") ?? null;
    if (!c || !g) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // the screen at the whole multiple above its size here, drawn nearest to nearest, then fitted
    const big = document.createElement("canvas");
    const bg = big.getContext("2d");
    const draw = () => {
      try {
        const quarter = rotate === 90 || rotate === 270;
        const [dw, dh] = quarter ? [c.height, c.width] : [c.width, c.height];
        // the display's own pixels (the core's canvas may hold them at its own whole multiple)
        const k = glass ? 1 : fittedMultiple(size.w, size.h, dw, dh);
        let from: HTMLCanvasElement = canvas;
        if (k > 1 && bg !== null) {
          if (big.width !== size.w * k || big.height !== size.h * k) {
            big.width = size.w * k;
            big.height = size.h * k;
          }
          bg.imageSmoothingEnabled = false;
          bg.drawImage(canvas, 0, 0, big.width, big.height);
          from = big;
        }
        g.setTransform(1, 0, 0, 1, 0, 0);
        g.clearRect(0, 0, c.width, c.height);
        g.imageSmoothingEnabled = true;
        g.imageSmoothingQuality = "high";
        g.translate(c.width / 2, c.height / 2);
        g.rotate((rotate * Math.PI) / 180);
        g.drawImage(from, -dw / 2, -dh / 2, dw, dh);
      } catch {
        // a canvas the core has not drawn on yet: the next frame
      }
    };
    const loop = () => {
      if (!document.hidden) draw();
      timer = setTimeout(loop, COPY_MS);
    };
    // the last picture once while paused, then nothing until the machine runs again
    timer = setTimeout(paused ? draw : loop, 0);
    return () => {
      clearTimeout(timer);
    };
  }, [canvas, rotate, paused, w, h, m, glass, size.w, size.h]);
  const veil = coreDims ? 0 : (100 - dim) / 100;
  return (
    <div
      className={styles.lcdPlaced}
      style={{
        left: `${box.x}px`,
        top: `${box.y}px`,
        width: `${w / dpr}px`,
        height: `${h / dpr}px`,
        ...(round === null ? {} : roundStyle(round, dpr, rotate)),
        ...(beneath ? { zIndex: 0 } : {}),
      }}
      aria-hidden="true"
      data-screen-copy=""
    >
      <canvas
        ref={own}
        className={styles.copy}
        width={w + 2 * m}
        height={h + 2 * m}
        style={{ ...placed(0, w / dpr, h / dpr, m / dpr) }}
      />
      <div className={styles.veil} style={{ opacity: veil }} />
    </div>
  );
}
