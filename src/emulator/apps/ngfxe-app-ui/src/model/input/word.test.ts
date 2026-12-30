// SPDX-License-Identifier: MPL-2.0
// A finger on a word of the display that is a key (`./word.ts`): pressed once it rests or as it lifts, and not at all
// where it goes away first or is one of two.

import { describe, expect, it } from "vitest";

import { HOLD_AFTER_MS, SLOP_PX } from "@ngfxe/ui-kit/tap";

import { WordPress } from "./word";

const made = () => {
  const said: string[] = [];
  let due: (() => void) | null = null;
  const word = new WordPress(
    5,
    { x: 100, y: 40 },
    {
      hold: (key) => said.push(`hold ${String(key)}`),
      release: () => said.push("release"),
      tap: (key) => said.push(`tap ${String(key)}`),
    },
    {
      set: (f, ms) => {
        expect(ms).toBe(HOLD_AFTER_MS);
        due = f;
        return 1;
      },
      clear: () => {
        due = null;
      },
    },
  );
  return { word, said, rests: () => due?.() };
};

describe("a finger on a word that is a key", () => {
  it("taps it as it lifts, and holds it once it rests until it lifts, wherever it goes then", () => {
    const tap = made();
    tap.word.move(100 + SLOP_PX, 40);
    tap.word.up(103, 42);
    tap.rests();
    expect(tap.said).toEqual(["tap 5"]);
    const hold = made();
    hold.rests();
    hold.word.move(300, 40);
    expect(hold.said).toEqual(["hold 5"]);
    hold.word.up(300, 40);
    hold.word.cancel();
    expect(hold.said).toEqual(["hold 5", "release"]);
  });

  it("presses nothing where it goes away first, is lost, or lifts elsewhere", () => {
    const gone = made();
    gone.word.move(100, 41 + SLOP_PX);
    gone.word.move(100, 40);
    gone.rests();
    gone.word.up(100, 40);
    const lost = made();
    lost.word.cancel();
    lost.rests();
    const flick = made();
    flick.word.up(160, 40);
    expect([gone.said, lost.said, flick.said]).toEqual([[], [], []]);
  });

  it("leaves the browser its scroll", () => {
    expect(made().word.scrolls).toBe(true);
  });
});
