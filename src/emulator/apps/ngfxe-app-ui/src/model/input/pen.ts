// SPDX-License-Identifier: MPL-2.0
// The pen: a finger or the mouse on a display that takes touch (`FaceDisplay.touch`), told to the core in the display's
// own pixels (`PhoneCommand`'s `touch`). The film over such a display feels one place at a time, so the first pointer
// on it is the pen until it lifts, and others there do nothing. A pen that leaves the display goes on along its edge.
// Its moves go out one a frame, the last of them; it lifts where it is. The events are
// `../../features/phone/PhoneUi.tsx`'s.

import type { FaceDisplay } from "../../core/types";
import { contains, PHONE, type Scene, type ScreenPlace } from "../skin/scene";

/** A place on one of the phone's displays, in its own pixels. */
export interface PenPlace {
  readonly display: number;
  readonly x: number;
  readonly y: number;
}

/** The pixel of a display of `w` x `h` under a point of the scene that has it at `screen`: the nearest one where the
 *  point is beside it. */
export function pixelAt(screen: ScreenPlace, size: Pick<FaceDisplay, "w" | "h">, x: number, y: number): PenPlace {
  const across = (x - screen.box.x) / screen.box.w;
  const down = (y - screen.box.y) / screen.box.h;
  // the picture lies turned clockwise in its box: back to its own directions
  const [u, v] =
    screen.rotate === 90
      ? [down, 1 - across]
      : screen.rotate === 180
        ? [1 - across, 1 - down]
        : screen.rotate === 270
          ? [1 - down, across]
          : [across, down];
  const kept = (share: number, n: number) => Math.min(n - 1, Math.max(0, Math.floor(share * n)));
  return { display: screen.display, x: kept(u, size.w), y: kept(v, size.h) };
}

/** Where a pointer at a point of the scene is on a display that takes touch; null: on none. With `on`, the display the
 *  pen came down on, its place there wherever the point is. */
export function penAt(
  scene: Pick<Scene, "items">,
  displays: readonly FaceDisplay[],
  x: number,
  y: number,
  on?: number,
): PenPlace | null {
  for (const item of scene.items) {
    if (item.device !== PHONE) continue;
    for (const screen of item.screens) {
      const display = displays[screen.display];
      if (display?.touch !== true) continue;
      if (on === undefined ? contains({ rect: screen.box }, x, y) : on === screen.display)
        return pixelAt(screen, display, x, y);
    }
  }
  return null;
}

/** When the pen's moves go out: the page's frames. */
export interface Frames {
  ask: (run: () => void) => number;
  drop: (id: number) => void;
}

const PAGE_FRAMES: Frames = {
  ask: (run) => requestAnimationFrame(run),
  drop: (id) => {
    cancelAnimationFrame(id);
  },
};

/** The pen of one phone view: which pointer it is, and where. */
export class Pen {
  readonly #tell: (at: PenPlace, down: boolean) => void;
  readonly #frames: Frames;
  #pointer: number | null = null;
  #at: PenPlace | null = null;
  #frame: number | null = null;

  /** `tell`: the pen is down at a place, or lifted from it. */
  constructor(tell: (at: PenPlace, down: boolean) => void, frames: Frames = PAGE_FRAMES) {
    this.#tell = tell;
    this.#frames = frames;
  }

  /** The display the pen is on; null: it is lifted. */
  get display(): number | null {
    return this.#at?.display ?? null;
  }

  /** Whether `pointer` is the pen. */
  is(pointer: number): boolean {
    return this.#pointer === pointer;
  }

  /** `pointer` comes down at a place; while another is the pen, nothing. */
  put(pointer: number, at: PenPlace): void {
    if (this.#pointer !== null && this.#pointer !== pointer) return;
    // its own lift was never seen
    this.lift();
    this.#pointer = pointer;
    this.#at = at;
    this.#tell(at, true);
  }

  /** The pen has moved to a place. */
  move(at: PenPlace): void {
    const was = this.#at;
    if (was === null || (was.x === at.x && was.y === at.y)) return;
    this.#at = at;
    this.#frame ??= this.#frames.ask(() => {
      this.#frame = null;
      if (this.#at !== null) this.#tell(this.#at, true);
    });
  }

  /** The pen lifts, where it is. */
  lift(): void {
    if (this.#frame !== null) this.#frames.drop(this.#frame);
    this.#frame = null;
    const at = this.#at;
    this.#pointer = null;
    this.#at = null;
    if (at !== null) this.#tell(at, false);
  }
}
