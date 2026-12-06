// SPDX-License-Identifier: MPL-2.0
// The drawn phone's side lights: a bar at each edge a signalling group shines from, in its colour at its level.

import { useRef } from "react";

import type { Face } from "../../../core/types";
import type { LightsHub } from "../../../model/lights/lights";
import styles from "../face/Face.module.css";
import { edgeGroups, type EdgeGroup } from "../../../model/lights/places";
import { useGlows } from "./useGlows";

/** The drawn phone's side lights: a bar along each signalling group's edge span, in its colour at its level, from the
 *  face's list (no shapes). */
export function EdgeLights({ face, hub }: { face: Face; hub: LightsHub }) {
  const groups = useMemoGroups(face);
  const els = useRef<(HTMLDivElement | null)[]>([]);
  useGlows(face, groups, hub, (k, g, opacity) => {
    const el = els.current[k];
    if (!el) return;
    const o = opacity.toFixed(3);
    if (el.style.opacity !== o) el.style.opacity = o;
    const c = `rgb(${g.rgb[0]} ${g.rgb[1]} ${g.rgb[2]})`;
    if (g.level > 0 && el.style.getPropertyValue("--light") !== c) el.style.setProperty("--light", c);
  });
  if (groups.length === 0) return null;
  return (
    <div className={styles.edgeLights} aria-hidden="true">
      {groups.map((g, k) => {
        const along = g.edge === "left" || g.edge === "right";
        const span = { [along ? "top" : "left"]: `${g.from}%`, [along ? "height" : "width"]: `${g.to - g.from}%` };
        return (
          <div
            key={g.light}
            ref={(el) => {
              els.current[k] = el;
            }}
            className={styles.edgeLight}
            data-edge={g.edge}
            data-light={g.light}
            style={{ opacity: 0, ...span }}
          />
        );
      })}
    </div>
  );
}

const memo = new WeakMap<Face, EdgeGroup[]>();

/** The face's edge groups, the same array for the same face (the glows' effect runs once per face). */
function useMemoGroups(face: Face): EdgeGroup[] {
  let g = memo.get(face);
  if (g === undefined) {
    g = edgeGroups(face);
    memo.set(face, g);
  }
  return g;
}
