// SPDX-License-Identifier: MPL-2.0
// Every phone's keys, for the tests that hold the drawn phone and the key map to all of them: written by
// `cargo xtask gen ts` from the phones' key sets (`ngfxe-catalogue/tests/key_faces.rs`), those of a family this build
// leaves out too, so a new phone is held by being there. No page imports this: a page has its phone's face.

import faces from "./generated/key-faces.json" with { type: "json" };
import type { Face } from "./generated/protocol.ts";

/** What a phone's face says of its keys, and its main display's size, which the drawn phone is built round. */
export interface KeyFaceCase extends Pick<
  Face,
  "names" | "kinds" | "functions" | "titles" | "places" | "nav" | "typing" | "lcd_w" | "lcd_h"
> {
  /** The product (`rh-20`), and the phone's name. */
  readonly product: string;
  readonly title: string;
  /** Its positions, on a phone whose board names them (`Face.poses`): one alone where nothing about it moves. */
  readonly poses?: Face["poses"];
}

/** Every phone. */
export const EVERY_KEY_FACE = faces as unknown as readonly KeyFaceCase[];

/** The phones whose keys are all reached at once: those of no more than one position. */
export const KEY_FACES = EVERY_KEY_FACE.filter((f) => (f.poses?.length ?? 0) < 2);
