// SPDX-License-Identifier: MPL-2.0
// The stage's one owner of the phone's motion (`docs/architecture/ui.md`, the shells): every room or size change a
// person makes is told before it is laid out, and once laid out the phone eases from where it stood to its new box
// (`./sizeMotion.ts`: the kit's `flip`, on the motion tokens):
// - a size chosen (size control, View sheet and menu, palette, keys, wheel, a pinch's step): the phone's scale changes,
//   the room's does not;
// - the docked menu panel shown or hidden, the bars hidden or shown, full screen on or off: the room changes, then "as
//   large as fits" with it, eased once over both from where the phone stood;
// - the keys of a phone without a keyboard put beside its large display or below it: they are there at once, and the
//   display alone eases, over them, so that none is seen to cross it.
//
// A change the window alone makes (a resize, a turn, another monitor) is laid out at once; what is left of a turn that a
// browser drew out in steps is eased once they rest (`../../../shared/layout/room.ts`). A part that changes the room says
// so through the store; the stage says when a new room is given (`roomWillChange`) and when the layout is done
// (`after`).

import { useEffect, useState } from "react";

import { reducedMotion } from "@ngfxe/ui-kit/env";

import { shownTimes } from "../../../model/skin/size";
import { RoomChanges, type RoomKeeper } from "../../../shared/layout/room";
import type { AppState, AppStore, PhoneSession } from "../../../store/store";
import { SizeMotion } from "./sizeMotion";

export class StageTransition implements RoomKeeper {
  /** The phone's size in motion: a pinch's step goes to the store (`setScale`). */
  readonly motion: SizeMotion;
  /** The room's changes so far: kept here, for a turn may bring another view of the phone with its first step. */
  readonly changes = new RoomChanges();
  /** Whether the menu is docked beside the stage (its panel's change is then the room's). */
  #docked = false;

  constructor(setScale: (n: number | "fit") => void, still: () => boolean = reducedMotion) {
    this.motion = new SizeMotion(still, setScale);
  }

  /** The menu docked beside the stage, or not (the stage says so as it lays itself out). */
  dock(on: boolean): void {
    this.#docked = on;
  }

  /** Called just before the stage is given a new room: a person's change takes the phone's place then, and so does what
   *  a window's steps came to (`rested`). */
  readonly roomWillChange = (rested = false): void => {
    if (rested) this.motion.expect();
    if (this.motion.expecting) this.motion.before();
  };

  /** A state change (`now`, from `was`): one a person made is told before it is laid out. */
  changed(now: AppState, was: AppState): void {
    const roomBy =
      (this.#docked && now.menu.panelOpen !== was.menu.panelOpen) ||
      (now.lying === was.lying && (now.barCollapsed !== was.barCollapsed || now.barsSaid !== was.barsSaid)) ||
      // on a phone's window only the browser's own full screen changes the room
      now.immersive !== was.immersive;
    if (roomBy) {
      this.motion.expect();
      this.motion.before();
    }
    const a = now.phone;
    const b = was.phone;
    const times = (p: PhoneSession) => shownTimes(p.size, p.scale, p.measure);
    if (a && a.session === b?.session && times(a) !== times(b) && (a.measure === b.measure || this.motion.expecting))
      this.motion.before(!roomBy && a.measure === b.measure);
    if (now.keysAt !== was.keysAt) this.motion.before(false, true);
  }

  /** The layout is done: the phone eases from where it stood (`recentre`: a size larger than the stage scrolled to its
   *  display first). */
  after(recentre?: () => void): void {
    this.motion.after(recentre);
  }
}

/** The stage's transition for `store`'s phone, following the store's changes for its life. */
export function useStageTransition(store: AppStore): StageTransition {
  const [t] = useState(
    () =>
      new StageTransition((n) => {
        store.getState().setScale(n);
      }),
  );
  useEffect(
    () =>
      store.subscribe((now, was) => {
        t.changed(now, was);
      }),
    [store, t],
  );
  return t;
}
