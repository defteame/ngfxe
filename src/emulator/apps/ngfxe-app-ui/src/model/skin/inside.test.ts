// SPDX-License-Identifier: MPL-2.0
// A keyboard inside the phone: a communicator's while it stands closed; never a fold's keypad, nor a phone's of one
// position (every phone of `@ngfxe/core/key-faces`).

import { KEY_FACES } from "@ngfxe/core/key-faces";
import { describe, expect, it } from "vitest";

import { communicatorOf, POSES_DISPLAYS, posesOfFace } from "../../core/mockDemos";
import { barFace } from "../../test/skins";
import { keyboardInside } from "./inside";

const COVER = [..."1 2 3 4 5 6 7 8 9 * 0 #".split(" "), "lsk", "rsk", "send", "end", "power"];

describe("a keyboard inside the phone", () => {
  it("is a communicator's while it stands closed", () => {
    const face = communicatorOf(barFace(128, 128, [], COVER));
    const inside = face.poses.map((p, pose) => [p.id, keyboardInside({ face, pose })]);
    expect(Object.fromEntries(inside)).toEqual({ closed: true, open: false });
  });

  it("is not a fold's keypad", () => {
    const bar = barFace(128, 128, [], COVER);
    const fold = { ...bar, form: "fold", displays: POSES_DISPLAYS, poses: posesOfFace(bar.names) } as const;
    expect(fold.poses.map((_, pose) => keyboardInside({ face: fold, pose }))).toEqual([false, false]);
  });

  it("is none of a phone of one position", () => {
    for (const f of KEY_FACES) expect(keyboardInside({ face: { ...f, poses: [] } }), f.product).toBe(false);
  });
});
