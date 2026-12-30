// SPDX-License-Identifier: MPL-2.0
// When the line at the stage's foot lies on the phone (`./docks.ts`). What waits for the keys to be quiet is the
// tests' (`../shell/DesktopStatusBar.test.tsx`).

import { describe, expect, it } from "vitest";

import type { Scene } from "../../../model/skin/scene";
import { lineOnPhone } from "./docks";

describe("the line at the stage's foot", () => {
  /** A phone 100 by 200 in the middle of a room 400 wide: a display at its head, a key 20 above its foot. */
  const scene = {
    w: 100,
    h: 200,
    items: [
      {
        frame: { x: 0, y: 0, w: 100, h: 200 },
        body: { x: 0, y: 0, w: 100, h: 200 },
        screens: [{ box: { x: 10, y: 10, w: 80, h: 80 } }],
        places: [{ key: 0, shape: { rect: { x: 40, y: 160, w: 20, h: 20 } } }],
      },
    ],
  } as unknown as Scene;
  const at = (height: number, sized: boolean) =>
    lineOnPhone(scene, { width: 400, height }, { x: 0, y: height - 36, w: 400, h: 36 }, sized);

  it("lies on the phone where it meets a key, and on the case of one sized to its room", () => {
    // 36 free under the phone: beside it
    expect([at(272, false), at(272, true)]).toEqual([false, false]);
    // the case alone
    expect([at(260, false), at(260, true)]).toEqual([false, true]);
    // its key
    expect([at(210, false), at(210, true)]).toEqual([true, true]);
  });
});
