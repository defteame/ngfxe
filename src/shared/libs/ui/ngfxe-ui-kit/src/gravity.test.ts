// SPDX-License-Identifier: MPL-2.0
// The device's sense of down and of how it is moved: its readings, and iOS's question, which a page need ask only once
// in its life.

import { describe, expect, it, vi } from "vitest";

import { askGravity, askMotion, followGravity, followMotion, gravityAsks, motionOffered } from "./gravity";

describe("the device's sense of down", () => {
  it("is told with its time until nobody follows, and never without a sensor", () => {
    const f = vi.fn();
    const stop = followGravity(f);
    const says = (beta: number | null, gamma: number | null) => {
      window.dispatchEvent(Object.assign(new Event("deviceorientation"), { beta, gamma }));
    };
    says(null, null);
    expect(f).not.toHaveBeenCalled();
    says(0, 0);
    expect(f).toHaveBeenCalledTimes(1);
    const [down, at] = f.mock.calls[0] as [{ z: number }, number];
    expect([down.z, typeof at]).toEqual([-1, "number"]);
    stop();
    says(0, 0);
    expect(f).toHaveBeenCalledTimes(1);
  });

  it("is had at once where nobody is asked, else by the person's answer", async () => {
    const of = (requestPermission?: () => Promise<string>, sensor = true) => {
      const win = Object.assign(new EventTarget(), {
        DeviceOrientationEvent: { requestPermission },
        setTimeout: (f: () => void) =>
          setTimeout(() => {
            if (sensor) win.dispatchEvent(Object.assign(new Event("deviceorientation"), { beta: 0, gamma: 0 }));
            f();
          }, 0),
        clearTimeout,
      });
      return win as unknown as Window;
    };
    expect([gravityAsks(of()), await askGravity(of())]).toEqual([false, true]);
    const yes = of(() => Promise.resolve("granted"));
    expect(gravityAsks(yes)).toBe(true);
    expect(await askGravity(of(() => Promise.resolve("denied")))).toBe(false);
    // asked from no tap
    expect(await askGravity(of(() => Promise.reject(new Error("NotAllowedError"))))).toBe(false);
    // allowed, and nothing says how the device is held
    expect(await askGravity(of(() => Promise.resolve("granted"), false))).toBe(false);
    expect(gravityAsks(yes)).toBe(true);
    expect(await askGravity(yes)).toBe(true);
    expect(gravityAsks(yes)).toBe(false);
  });
});

describe("how the device is moved", () => {
  it("is told until nobody follows, without the pull of the earth where the device takes it out", () => {
    const f = vi.fn();
    const stop = followMotion(f);
    const says = (moved: object) => window.dispatchEvent(Object.assign(new Event("devicemotion"), moved));
    says({ acceleration: { x: 3 }, accelerationIncludingGravity: { x: 9 } });
    says({ acceleration: null, accelerationIncludingGravity: { x: 9 } });
    says({ acceleration: null, accelerationIncludingGravity: null });
    expect(f.mock.calls).toEqual([[3], [9], [0]]);
    stop();
    says({ acceleration: { x: 3 } });
    expect(f).toHaveBeenCalledTimes(3);
  });

  it("is offered by some browsers alone, and had by the person's answer where they are asked", async () => {
    const of = (DeviceMotionEvent: object) => ({ DeviceMotionEvent }) as unknown as Window;
    expect([motionOffered({} as Window), motionOffered(of({}))]).toEqual([false, true]);
    expect(await askMotion(of({}))).toBe(true);
    const answered = (word: string) => askMotion(of({ requestPermission: () => Promise.resolve(word) }));
    expect([await answered("granted"), await answered("denied")]).toEqual([true, false]);
    const refused = () => Promise.reject(new Error("NotAllowedError"));
    expect(await askMotion(of({ requestPermission: refused }))).toBe(false);
  });
});
