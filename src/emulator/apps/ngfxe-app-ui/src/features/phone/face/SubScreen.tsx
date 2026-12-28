// SPDX-License-Identifier: MPL-2.0
// Another of the phone's displays where a view places it — the two-pose phone's sub display on its closed lid: a canvas
// of its own the core draws at the display's own pixels (`Core.attachSubDisplay`), laid over the display's place and
// turned with it, veiled as the screen is where the core does not dim it. Drawn larger than its pixels, each is its
// nearest; drawn smaller, they are filtered, so none is left out. On a core that draws the main display alone, the place
// is marked as not drawn, and says so.

import { useEffect, useState } from "react";

import { useApp, useCore } from "../../../store/context";
import styles from "./Face.module.css";
import { turned } from "./Lcd";

interface SubScreenProps {
  /** The display: its index in the face's displays (1 and on), its id and its own size, pixels. */
  display: number;
  id: string;
  size: { w: number; h: number };
  /** Where it is drawn in its parent, CSS pixels. */
  box: { x: number; y: number; w: number; h: number };
  /** How far the display's picture is turned, clockwise: 0, 90, 180 or 270. */
  rotate: number;
  /** The light's factor, 40..100 (`dimFactor`): a veil over it where the core does not dim the screen itself. */
  dim: number;
}

/** Whether the display is drawn smaller than its own pixels: fewer of the window's device pixels across or down than
 *  it has. */
function smaller(size: { w: number; h: number }, box: { w: number; h: number }, rotate: number): boolean {
  const [w, h] = rotate === 90 || rotate === 270 ? [box.h, box.w] : [box.w, box.h];
  const dpr = window.devicePixelRatio;
  return w * dpr < size.w - 1e-6 || h * dpr < size.h - 1e-6;
}

/** One of the phone's other displays in its place (module head). */
export function SubScreen({ display, id, size, box, rotate, dim }: SubScreenProps) {
  const core = useCore();
  const coreDims = useApp((s) => s.info?.dims === true);
  const [canvas, setCanvas] = useState<HTMLCanvasElement | null>(null);
  useEffect(() => {
    if (!canvas || !core.attachSubDisplay) return;
    return core.attachSubDisplay(display, canvas);
  }, [core, canvas, display]);
  const place = { left: `${box.x}px`, top: `${box.y}px`, width: `${box.w}px`, height: `${box.h}px` };
  if (!core.attachSubDisplay) {
    return (
      <div
        className={styles.subUndrawn}
        style={place}
        role="img"
        aria-label={`The ${id} display (not drawn)`}
        data-sub-display={id}
        data-drawn="false"
      />
    );
  }
  return (
    <div className={styles.lcdPlaced} style={place} data-sub-display={id} data-drawn="true">
      <canvas
        // a canvas is one display's for good: the core keeps its control
        key={display}
        ref={setCanvas}
        className={styles.canvas}
        width={size.w}
        height={size.h}
        role="img"
        aria-label={`The phone's ${id} display`}
        style={{
          ...turned(rotate, box.w, box.h),
          // smaller than its pixels: filtered, never a pixel row dropped
          ...(smaller(size, box, rotate) ? { imageRendering: "auto" } : {}),
        }}
      />
      <div className={styles.veil} style={{ opacity: coreDims ? 0 : (100 - dim) / 100 }} aria-hidden="true" />
    </div>
  );
}
