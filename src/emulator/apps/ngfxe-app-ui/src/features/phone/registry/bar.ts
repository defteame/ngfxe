// SPDX-License-Identifier: MPL-2.0
// What the app's bar holds for the running phone, whole and in its order: the phone's status (`./meters.tsx`), then the
// controls (`./stage.tsx`). It is read from the two registries and is no list of its own. Every phone has the same bar:
// what differs is the lid's button, where a phone has no lid, and what the window has no room for, never the order. How
// the phone is shown and how the page lies are not asked: a bar at the phone's foot and one that stands beside it hold
// the same.

import { metersShown, type Meter, type MeterProps } from "./meters";
import { stageControls, type StageControl, type StageNow } from "./stage";

/** A computer's and a tablet's bar under the stage (`end`: its controls are at its end), or a phone's window's. */
export type BarPlace = "end" | "bar";

/** What a bar is read for: the phone, and what its meters are drawn from. */
export interface BarNow extends StageNow {
  readonly meters: Omit<MeterProps, "place">;
}

export interface BarItems {
  readonly status: readonly Meter[];
  readonly controls: readonly StageControl[];
}

export function barItems(place: BarPlace, now: BarNow): BarItems {
  return {
    status: metersShown({ ...now.meters, place: place === "bar" ? "line" : "bar" }),
    controls: stageControls(place, now),
  };
}
