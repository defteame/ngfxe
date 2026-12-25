// SPDX-License-Identifier: MPL-2.0
// Where the phone's asks stand (`./docks.ts`): on every look of every registered board, in every window
// (`../../../test/windows.ts`), over no key but the power key. What waits for the keys to be quiet is the shells' tests'
// (`../shell/DesktopStatusBar.test.tsx`).

import { describe, expect, it } from "vitest";

import type { Room } from "../../../model/skin/layout";
import type { Presenter } from "../../../model/skin/presenter";
import { keysClear, type Box, type Scene } from "../../../model/skin/scene";
import { roomOn, SUITE, WINDOWS, type Win } from "../../../test/windows";
import { asksSpan, type AsksSpan } from "./docks";

/** The browser's windows, and an old small phone's. */
const ALL: readonly Win[] = [
  ...WINDOWS,
  { tag: "phone 320x568", width: 320, height: 568, finger: true, menu: 0, immersive: false, dpr: 2 },
  { tag: "desktop 800x600 rail", width: 800, height: 600, finger: false, menu: 48, immersive: false, dpr: 1 },
];
const INSET = 16;
/** The column's width in a stage (`./StageArea.tsx`). */
const columnIn = (width: number) => Math.round(Math.min(380, Math.max(280, width * 0.4)));

/** How tall a card with the usual words is drawn at a width: the tallest of them, as a browser draws them under a
 *  finger, whose buttons are larger, and under a mouse (measured, `../panels/MediaAskBar.tsx`). */
const drawnAt = (width: number, finger: boolean) => {
  const [, tall] = (finger
    ? [
        [320, 146],
        [300, 162],
        [240, 180],
        [230, 228],
        [200, 250],
        [0, 268],
      ]
    : [
        [280, 122],
        [250, 158],
        [210, 158],
        [190, 194],
        [0, 230],
      ]
  ).find(([least = 0]) => width >= least) ?? [0, 0];
  return tall ?? 0;
};
/** The least a card shows without a scroll: "No camera found", its words and its buttons. */
const LEAST = 128;

/** The card as the stage lays it, measured and laid again until it stands still. */
function settled(p: Presenter, w: Win, power: number): { scene: Scene; room: Room; box: Box; span: AsksSpan } {
  const { scene, room } = roomOn(p, w);
  const band = w.tag.startsWith("phone") && w.width < w.height;
  const inset = band ? 8 : INSET;
  let tall = 0;
  for (let turn = 0; turn < 6; turn++) {
    const span = asksSpan(scene, room, { band, inset, top: inset, column: columnIn(room.width), tall, power });
    const now = Math.min(drawnAt(span.right - span.left, w.finger), span.foot - span.top);
    if (now === tall)
      return { scene, room, span, box: { x: span.left, y: span.top, w: span.right - span.left, h: tall } };
    tall = now;
  }
  throw new Error(`${w.tag}: never still`);
}

describe.each(SUITE)("the ask — $title", ({ p, face }) => {
  const power = face.names.indexOf("power");
  it("stands over no key but the power key, on every window", () => {
    const wrong: string[] = [];
    for (const w of ALL) {
      const { scene, room, box, span } = settled(p, w, power);
      const keys = {
        ...scene,
        items: scene.items.map((i) => ({
          ...i,
          screens: [],
          places: i.places.filter((q) => !("key" in q) || q.key !== power),
        })),
      };
      const inWindow = box.x >= 8 && box.x + box.w <= room.width - 8;
      if (!inWindow || box.w < 180 || span.foot - box.y < LEAST || !keysClear(keys, room, box))
        wrong.push(`${w.tag}: ${JSON.stringify({ ...box, foot: span.foot })}`);
    }
    expect(wrong).toEqual([]);
  });
});
