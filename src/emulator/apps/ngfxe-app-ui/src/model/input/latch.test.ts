// SPDX-License-Identifier: MPL-2.0
// Keys kept for the next one (`./latch.ts`): what reaches the phone, in its order, and which are said to be kept.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Latch } from "./latch";

const [A, B, LEFT, SHIFT, CTRL] = [1, 2, 3, 10, 11];

function latch() {
  const sent: string[] = [];
  const said: number[][] = [];
  const pressed: number[] = [];
  const l = new Latch(
    {
      pressKey: (key, down) => {
        sent.push(`${down ? "+" : "-"}${String(key)}`);
      },
      command: () => undefined,
    },
    { hold: new Set([SHIFT, CTRL]), through: (held, key) => held === SHIFT && key === LEFT },
    (kept) => {
      said.push([...kept]);
    },
    (key) => {
      pressed.push(key);
    },
  );
  const tap = (...keys: number[]) => {
    for (const k of keys) {
      l.pressKey(k, true);
      l.pressKey(k, false);
    }
  };
  return { l, tap, sent, said, pressed };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["performance"] });
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a key kept for the next one", () => {
  it("stays down after a tap and goes with the next key as that comes up", () => {
    const { tap, sent, said, pressed } = latch();
    tap(SHIFT);
    expect(sent).toEqual(["+10"]);
    expect(said.at(-1)).toEqual([SHIFT]);
    tap(A);
    expect(sent).toEqual(["+10", "+1", "-1", "-10"]);
    expect(said.at(-1)).toEqual([]);
    tap(B);
    expect(sent.slice(4)).toEqual(["+2", "-2"]);
    expect(pressed).toEqual([A, B]);
  });

  it("is let go by a second tap", () => {
    const { tap, sent, said } = latch();
    tap(SHIFT, SHIFT);
    expect(sent).toEqual(["+10", "-10"]);
    expect(said.at(-1)).toEqual([]);
  });

  it("goes on through the keys that work with it held", () => {
    const { tap, sent, said } = latch();
    tap(SHIFT, LEFT, LEFT);
    expect(sent).toEqual(["+10", "+3", "-3", "+3", "-3"]);
    expect(said.at(-1)).toEqual([SHIFT]);
    tap(A);
    expect(sent.at(-1)).toBe("-10");
  });

  it("is kept with another, and both go with the next key", () => {
    const { tap, sent } = latch();
    tap(SHIFT, CTRL, A);
    expect(sent.slice(0, 4)).toEqual(["+10", "+11", "+1", "-1"]);
    expect(sent.slice(4).sort()).toEqual(["-10", "-11"]);
  });

  it("is an ordinary key when it is held, alone or with another", () => {
    const { l, tap, sent, said } = latch();
    l.pressKey(SHIFT, true);
    vi.advanceTimersByTime(600);
    l.pressKey(SHIFT, false);
    expect(sent).toEqual(["+10", "-10"]);
    l.pressKey(SHIFT, true);
    tap(A, B);
    expect(sent.slice(2)).toEqual(["+10", "+1", "-1", "+2", "-2"]);
    l.pressKey(SHIFT, false);
    expect(sent.at(-1)).toBe("-10");
    expect(said.every((kept) => kept.length === 0)).toBe(true);
  });

  it("is kept no more once another key was down as it came", () => {
    const { l, sent } = latch();
    l.pressKey(A, true);
    l.pressKey(SHIFT, true);
    l.pressKey(SHIFT, false);
    l.pressKey(A, false);
    expect(sent).toEqual(["+1", "+10", "-10", "-1"]);
  });

  it("goes with the last of two keys pressed over each other", () => {
    const { l, tap, sent } = latch();
    tap(SHIFT);
    l.pressKey(A, true);
    l.pressKey(B, true);
    l.pressKey(A, false);
    expect(sent.at(-1)).toBe("-1");
    l.pressKey(B, false);
    expect(sent.slice(-2)).toEqual(["-2", "-10"]);
  });

  it("goes with a key of the computer's keyboard, and with the page", () => {
    const { l, tap, sent } = latch();
    tap(SHIFT);
    l.other(LEFT);
    expect(sent).toEqual(["+10"]);
    l.other(null);
    expect(sent).toEqual(["+10", "-10"]);
    tap(CTRL);
    l.end();
    l.end();
    expect(sent.slice(2)).toEqual(["+11", "-11"]);
  });
});
