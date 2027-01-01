// SPDX-License-Identifier: MPL-2.0
// A finger's tap told from a scroll: the rule's two shapes, a control that acts once and one that holds.

import { describe, expect, it } from "vitest";

import {
  byFinger,
  byNoPointer,
  FingerPress,
  FingerTap,
  HOLD_AFTER_MS,
  SLOP_PX,
  type Clock,
  type PointerLike,
} from "./tap";

const finger = (x: number, y: number, pointerId = 1): PointerLike => ({
  pointerId,
  pointerType: "touch",
  clientX: x,
  clientY: y,
  button: 0,
});
const mouse = (x: number, y: number): PointerLike => ({ pointerId: 1, pointerType: "mouse", clientX: x, clientY: y });

/** A clock the test moves by hand. */
function handClock() {
  let now = 0;
  const due = new Map<number, { at: number; f: () => void }>();
  let next = 1;
  const clock: Clock = {
    set(f, ms) {
      const id = next++;
      due.set(id, { at: now + ms, f });
      return id;
    },
    clear(t) {
      due.delete(t as number);
    },
  };
  const advance = (ms: number) => {
    now += ms;
    for (const [id, d] of [...due]) {
      if (d.at <= now) {
        due.delete(id);
        d.f();
      }
    }
  };
  return { clock, advance };
}

describe("byFinger", () => {
  it("is a touch's and a pen's, never the mouse's", () => {
    expect(byFinger({ pointerType: "touch" })).toBe(true);
    expect(byFinger({ pointerType: "pen" })).toBe(true);
    expect(byFinger({ pointerType: "mouse" })).toBe(false);
    expect(byFinger({ pointerType: "" })).toBe(false);
    expect(byFinger({})).toBe(false);
  });
});

describe("byNoPointer", () => {
  const click = (detail: number, nativeEvent: Event) => ({ detail, nativeEvent });

  it("is the keyboard's click and a screen reader's", () => {
    expect(byNoPointer(click(0, new MouseEvent("click")))).toBe(true);
    expect(byNoPointer(click(0, new PointerEvent("click", { pointerId: -1, pointerType: "" })))).toBe(true);
  });

  it("is no pointer's click, not one that an older Chromium counts as none", () => {
    expect(byNoPointer(click(1, new MouseEvent("click", { detail: 1 })))).toBe(false);
    expect(byNoPointer(click(1, new PointerEvent("click", { detail: 1, pointerType: "mouse" })))).toBe(false);
    expect(byNoPointer(click(0, new PointerEvent("click", { detail: 0, pointerType: "touch" })))).toBe(false);
  });
});

describe("a control that acts once (FingerTap)", () => {
  it("taps where the finger comes up where it went down", () => {
    const t = new FingerTap();
    t.down(finger(100, 100));
    t.move(finger(103, 104));
    t.up(finger(103, 104));
    expect(t.fingered()).toBe(true);
    expect(t.tapped()).toBe(true);
    // a tap is taken once
    expect(t.tapped()).toBe(false);
  });

  it("takes a finger that moved past the slop for a scroll, even back where it began", () => {
    const t = new FingerTap();
    t.down(finger(100, 100));
    t.move(finger(100, 100 - SLOP_PX - 1));
    t.move(finger(100, 100));
    t.up(finger(100, 100));
    expect(t.fingered()).toBe(true);
    expect(t.tapped()).toBe(false);
  });

  it("taps within the slop, not past it", () => {
    const at = new FingerTap();
    at.down(finger(0, 0));
    at.up(finger(SLOP_PX, 0));
    expect(at.tapped()).toBe(true);
    const past = new FingerTap();
    past.down(finger(0, 0));
    past.up(finger(SLOP_PX + 0.5, 0));
    expect(past.tapped()).toBe(false);
  });

  it("does nothing for a finger the browser took for a pan (pointercancel)", () => {
    const t = new FingerTap();
    t.down(finger(10, 10));
    t.cancel(finger(10, 10));
    // a click the browser sends after all is the scroll's end, not a tap
    expect(t.fingered()).toBe(true);
    expect(t.tapped()).toBe(false);
  });

  it("leaves the mouse's and the keyboard's clicks to the control", () => {
    const t = new FingerTap();
    expect(t.fingered()).toBe(false);
    t.down(mouse(10, 10));
    t.up(mouse(10, 10));
    expect(t.fingered()).toBe(false);
    // a finger's tap, then the keyboard's click: the keyboard's is not the finger's
    t.down(finger(10, 10));
    t.up(finger(10, 10));
    expect(t.tapped()).toBe(true);
    expect(t.fingered()).toBe(false);
  });

  it("follows only the finger that went down", () => {
    const t = new FingerTap();
    t.down(finger(10, 10, 1));
    t.move(finger(200, 10, 2));
    t.cancel(finger(200, 10, 2));
    t.up(finger(10, 10, 1));
    expect(t.tapped()).toBe(true);
  });
});

describe("a control that holds while pressed (FingerPress)", () => {
  const actions = () => {
    const did: string[] = [];
    return {
      did,
      on: {
        press: () => did.push("press"),
        release: () => did.push("release"),
        tap: () => did.push("tap"),
      },
    };
  };

  it("presses a finger still for the delay, and lets go when it lifts", () => {
    const { clock, advance } = handClock();
    const a = actions();
    const f = new FingerPress(a.on, HOLD_AFTER_MS, SLOP_PX, clock);
    f.down(finger(50, 50));
    advance(HOLD_AFTER_MS - 1);
    expect(a.did).toEqual([]);
    advance(1);
    expect(a.did).toEqual(["press"]);
    expect(f.pressed).toBe(true);
    // held wherever the finger goes, as the mouse's press is
    f.move(finger(50, 200));
    expect(a.did).toEqual(["press"]);
    f.up(finger(50, 200));
    expect(a.did).toEqual(["press", "release"]);
    expect(f.pressed).toBe(false);
  });

  it("taps a finger that lifts before the delay", () => {
    const { clock, advance } = handClock();
    const a = actions();
    const f = new FingerPress(a.on, HOLD_AFTER_MS, SLOP_PX, clock);
    f.down(finger(50, 50));
    advance(40);
    f.up(finger(52, 51));
    advance(HOLD_AFTER_MS);
    expect(a.did).toEqual(["tap"]);
  });

  it("does nothing for a finger that scrolls: moved past the slop, or cancelled, before the delay", () => {
    const { clock, advance } = handClock();
    const a = actions();
    const f = new FingerPress(a.on, HOLD_AFTER_MS, SLOP_PX, clock);
    f.down(finger(50, 50));
    advance(30);
    f.move(finger(50, 50 - SLOP_PX - 2));
    advance(HOLD_AFTER_MS);
    f.up(finger(50, 10));
    expect(a.did).toEqual([]);
    f.down(finger(50, 50));
    advance(20);
    f.cancel(finger(50, 50));
    advance(HOLD_AFTER_MS);
    expect(a.did).toEqual([]);
  });

  it("lets go of a press the browser takes for a pan after it", () => {
    const { clock, advance } = handClock();
    const a = actions();
    const f = new FingerPress(a.on, HOLD_AFTER_MS, SLOP_PX, clock);
    f.down(finger(50, 50));
    advance(HOLD_AFTER_MS);
    f.cancel(finger(50, 80));
    expect(a.did).toEqual(["press", "release"]);
  });

  it("with no delay (a plug: one press) is a tap or nothing", () => {
    const { clock, advance } = handClock();
    const a = actions();
    const f = new FingerPress(a.on, Infinity, SLOP_PX, clock);
    f.down(finger(50, 50));
    advance(5000);
    expect(a.did).toEqual([]);
    f.up(finger(50, 50));
    expect(a.did).toEqual(["tap"]);
    f.down(finger(50, 50));
    advance(5000);
    f.cancel(finger(50, 50));
    expect(a.did).toEqual(["tap"]);
  });

  it("is not the mouse's", () => {
    const { clock, advance } = handClock();
    const a = actions();
    const f = new FingerPress(a.on, HOLD_AFTER_MS, SLOP_PX, clock);
    f.down(mouse(5, 5));
    advance(HOLD_AFTER_MS);
    f.up(mouse(5, 5));
    expect(a.did).toEqual([]);
  });
});
