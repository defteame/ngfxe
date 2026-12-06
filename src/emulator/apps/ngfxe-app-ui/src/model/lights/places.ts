// SPDX-License-Identifier: MPL-2.0
// Where a phone's lights show: places that show the face's lights, and the signalling groups on the drawn phone's
// edges.

import type { Face } from "../../core/types";

/** A place that shows lights: the face's light or group it names, and the page's colour where the face gives none (the
 *  keypad light's warm white). A skin's place names one light and glows in its colour, at its level. */
export interface Place {
  light: string;
  rgb?: [number, number, number] | null | undefined;
}

/** A signalling group on an edge of the drawn phone: its name, edge and span (percent). */
export interface EdgeGroup extends Place {
  edge: "left" | "right" | "top" | "bottom";
  from: number;
  to: number;
}

/** The face's signalling groups on the phone's edges, each once (the drawn phone's bars). */
export function edgeGroups(face: Face): EdgeGroup[] {
  const out: EdgeGroup[] = [];
  for (const l of face.lights) {
    if (!l.signals || out.some((g) => g.light === l.group)) continue;
    if (l.edge !== "left" && l.edge !== "right" && l.edge !== "top" && l.edge !== "bottom") continue;
    out.push({ light: l.group, edge: l.edge, from: l.from, to: l.to });
  }
  return out;
}
