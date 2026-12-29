// SPDX-License-Identifier: MPL-2.0
// The stage's one owner of the phone's motion (`docs/architecture/ui.md`, the shells): every room or size change a
// person makes is told before it is laid out, and once laid out the phone eases from where it stood to its new box
// (`./sizeMotion.ts`: the kit's `flip`, on the motion tokens):
// - a size chosen (size control, View sheet and menu, palette, keys, wheel, a pinch's step): the phone's scale changes,
//   the room's does not;
// - the docked menu panel shown or hidden, the phone's bar hidden or shown, the immersive view on or off: the room
//   changes, then "as large as fits" with it, eased once over both from where the phone stood.
//
// A change the window alone makes (a resize, a turn, another monitor) is laid out at once. A part that changes the room
// says so through the store; the stage says when a new room is given (`roomWillChange`) and when the layout is done
// (`after`).

import { useEffect, useState } from "react";

import { reducedMotion } from "@ngfxe/ui-kit/env";

import { shownTimes } from "../../../model/skin/size";
import type { AppState, AppStore, PhoneSession } from "../../../store/store";
import { SizeMotion } from "./sizeMotion";

export class StageTransition {
  /** The phone's size in motion: a pinch's steps go to the store (`setScale`). */
  readonly motion: SizeMotion;
  /** Whether the menu is docked beside the stage (its panel's change is then the room's). */
  #docked = false;
  /** Whether the phone's bar stands under the stage or beside it (hiding it is then the room's change). */
  #lined = false;

  constructor(setScale: (n: number) => void, still: () => boolean = reducedMotion) {
    this.motion = new SizeMotion(still, setScale);
  }

  /** The menu docked beside the stage, or not (the stage says so as it lays itself out). */
  dock(on: boolean): void {
    this.#docked = on;
  }

  /** The phone's bar under the stage or beside it, or not (the stage says so as it lays itself out). */
  line(on: boolean): void {
    this.#lined = on;
  }

  /** Called just before the stage is given a new room: a person's change takes the phone's place then. */
  readonly roomWillChange = (): void => {
    if (this.motion.expecting) this.motion.before();
  };

  /** A state change (`now`, from `was`): one a person made is told before it is laid out. */
  changed(now: AppState, was: AppState): void {
    const roomBy =
      (this.#docked && now.menu.panelOpen !== was.menu.panelOpen) ||
      (this.#lined && now.barCollapsed !== was.barCollapsed) ||
      now.immersive !== was.immersive ||
      // not as the page turns, which moves all of it
      (now.lyingImmersive !== was.lyingImmersive && now.lyingImmersive !== null && was.lyingImmersive !== null);
    if (roomBy) {
      this.motion.expect();
      this.motion.before();
    }
    const a = now.phone;
    const b = was.phone;
    const times = (p: PhoneSession) => shownTimes(p.size, p.scale, p.measure);
    if (a && a.session === b?.session && times(a) !== times(b) && (a.measure === b.measure || this.motion.expecting))
      this.motion.before();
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
