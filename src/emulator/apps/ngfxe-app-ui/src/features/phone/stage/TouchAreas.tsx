// SPDX-License-Identifier: MPL-2.0
// The phone's touch areas drawn over it (flag `debug.touch`, `?touch`): which key a finger at each scene point presses
// (`../../../model/skin/touch.ts`), each key its own colour, sampled every two CSS pixels at the scene's size: the
// areas as a finger finds them, not a drawing of their rules. Takes no pointer.

import { useEffect, useRef } from "react";

import { flagOn, pageFlags } from "../../../core/flags";
import type { Scene } from "../../../model/skin/scene";
import { touchHit, type Reach } from "../../../model/skin/touch";

/** Whether the page asks for the touch areas: the flag `debug.touch` (`?touch`, or the environment's). */
export function touchAreasAsked(): boolean {
  return flagOn(pageFlags(), "debug.touch");
}

const STEP = 2;

/** A key's colour: hues spread by the golden angle, so neighbours differ. */
function hueOf(key: number): number {
  return (key * 137.508) % 360;
}

export function TouchAreas({ scene, reach }: { scene: Scene; reach: Reach }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  // the ground round the scene too, as far as a side key reaches
  const pad = Math.ceil(reach.edge + reach.contact);
  useEffect(() => {
    const c = canvas.current;
    const g = c?.getContext("2d");
    if (!c || !g) return;
    const w = Math.ceil((scene.w + 2 * pad) / STEP);
    const h = Math.ceil((scene.h + 2 * pad) / STEP);
    c.width = w;
    c.height = h;
    g.clearRect(0, 0, w, h);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const hit = touchHit(scene, x * STEP + STEP / 2 - pad, y * STEP + STEP / 2 - pad, reach);
        if (hit === null || !("key" in hit)) continue;
        g.fillStyle = `hsl(${hueOf(hit.key)} 85% 50% / 0.42)`;
        g.fillRect(x, y, 1, 1);
      }
    }
  }, [scene, reach, pad]);
  return (
    <canvas
      ref={canvas}
      aria-hidden="true"
      data-touch-areas=""
      className="pointer-events-none absolute z-(--z-chrome) [image-rendering:pixelated]"
      style={{ left: `${-pad}px`, top: `${-pad}px`, width: `${scene.w + 2 * pad}px`, height: `${scene.h + 2 * pad}px` }}
    />
  );
}
