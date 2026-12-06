// SPDX-License-Identifier: MPL-2.0
// The places' glows as the lights' reports come: each place's colour and opacity written at once, as played or steady
// under prefers-reduced-motion, a level shown as bright as the LED's light (`../../../model/lights/lights.ts`).

import { useEffect, useLayoutEffect, useRef } from "react";

import type { Face } from "../../../core/types";
import {
  STEADY_STEP_MS,
  Steady,
  glowOf,
  membersOf,
  shown,
  type Glow,
  type LightsHub,
} from "../../../model/lights/lights";
import type { Place } from "../../../model/lights/places";
import { reducedMotion } from "@ngfxe/ui-kit/env";

/** The places' glows as the hub's reports come: `apply(k, glow, opacity)` for place `k` (its opacity the level as a
 *  glow shows it, `shown`), at each report (as played: the peak for a frame, then the level now) or, under
 *  `prefers-reduced-motion`, a step every half second of the two-second means. */
export function useGlows(
  face: Face,
  places: readonly Place[],
  hub: LightsHub,
  apply: (k: number, g: Glow, opacity: number) => void,
): void {
  const write = useRef(apply);
  useLayoutEffect(() => {
    write.current = apply;
  });
  useEffect(() => {
    if (places.length === 0) return;
    const members = places.map((p) => membersOf(face.lights, p.light));
    const paint = (levels: readonly number[]) => {
      places.forEach((p, k) => {
        const g = glowOf(face.lights, members[k] ?? [], levels, p.rgb ?? null);
        write.current(k, g, shown(g.level));
      });
    };
    paint(hub.now);
    if (reducedMotion()) {
      const steady = new Steady();
      const now = () => performance.now();
      steady.take(now(), hub.mean);
      const off = hub.listen(() => {
        steady.take(now(), hub.mean);
      });
      const timer = setInterval(() => {
        paint(steady.levels(now(), face.lights.length));
      }, STEADY_STEP_MS);
      return () => {
        off();
        clearInterval(timer);
      };
    }
    let frame = 0;
    const off = hub.listen((r) => {
      if (frame !== 0) cancelAnimationFrame(frame);
      frame = 0;
      if (r === null) {
        paint(hub.now);
        return;
      }
      // as played: the window's peak for a frame (a flash shorter than the window shows), then its level now
      paint(hub.peak);
      if (hub.peak.some((v, i) => v !== hub.now[i])) {
        frame = requestAnimationFrame(() => {
          frame = 0;
          paint(hub.now);
        });
      }
    });
    return () => {
      off();
      if (frame !== 0) cancelAnimationFrame(frame);
    };
  }, [face, places, hub]);
}
