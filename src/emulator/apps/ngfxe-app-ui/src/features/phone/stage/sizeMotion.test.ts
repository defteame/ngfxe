// SPDX-License-Identifier: MPL-2.0
// The phone's size in motion: a pinch steps the size past each threshold (with a margin against tremor), with a few
// percent of hint between, about the display's centre, and ends on a step; a size or room change eases in from where
// the phone stood, every one the same ease, the box marked while it eases; none under reduced motion.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { PINCH_GIVE, PINCH_MARGIN, pinchHint, pinchStep, SizeMotion } from "./sizeMotion";

/** An animation as `flip` gives it: its end (`finish`, by hand) and its cancel told to its listeners. */
function animation() {
  const heard: Record<string, (() => void)[]> = {};
  let cancels = 0;
  const a = {
    cancel: () => {
      cancels++;
      for (const f of heard.cancel ?? []) f();
    },
    addEventListener: (type: string, f: () => void) => {
      (heard[type] ??= []).push(f);
    },
    finish: () => {
      for (const f of heard.finish ?? []) f();
    },
    cancels: () => cancels,
  };
  return a as unknown as Animation & { finish: () => void; cancels: () => number };
}

/** A box laid out at `left`, `top`, `w` wide (its holder its parent), its `animate` recorded. */
function box(left: number, top: number, w: number) {
  const host = document.createElement("div");
  const el = document.createElement("div");
  host.append(el);
  const animate = vi.fn(animation);
  el.animate = animate;
  let rect = new DOMRect(left, top, w, w * 2);
  el.getBoundingClientRect = () => rect;
  return {
    el,
    host,
    animate,
    layout(r: DOMRect) {
      rect = r;
    },
  };
}

beforeEach(() => {
  document.documentElement.style.setProperty("--dur-size", "220ms");
  document.documentElement.style.setProperty("--ease-out", "cubic-bezier(0.2, 0, 0, 1)");
});

afterEach(() => {
  document.documentElement.style.removeProperty("--dur-size");
  document.documentElement.style.removeProperty("--ease-out");
  vi.restoreAllMocks();
});

describe("a pinch's steps", () => {
  it("moves one step past each threshold, with a margin, within the smallest and the largest", () => {
    // from 4×: 4.5 and the margin to step up, 3.5 less it to step down
    expect(pinchStep(4.55, 4, 1, 8)).toBe(4);
    expect(pinchStep(4.5 + PINCH_MARGIN, 4, 1, 8)).toBe(5);
    expect(pinchStep(3.5 - PINCH_MARGIN, 4, 1, 8)).toBe(3);
    expect(pinchStep(3.45, 4, 1, 8)).toBe(4);
    // a long pinch: a step for each threshold it passed
    expect(pinchStep(7.2, 4, 1, 8)).toBe(7);
    expect(pinchStep(20, 4, 1, 8)).toBe(8);
    expect(pinchStep(0.2, 4, 1, 8)).toBe(1);
  });

  it("does not step back at the threshold it just passed (a hand's tremor)", () => {
    const up = pinchStep(4.62, 4, 1, 8);
    expect(up).toBe(5);
    expect(pinchStep(4.55, up, 1, 8)).toBe(5);
    expect(pinchStep(4.45, up, 1, 8)).toBe(5);
  });

  it("hints a few percent towards the fingers, eased, never more, by the way to the next threshold at every size", () => {
    expect(pinchHint(4, 4)).toBe(1);
    // as far towards the next threshold at 1x as at 7x: the same hint
    expect(pinchHint(1.3, 1)).toBeCloseTo(pinchHint(7.3, 7), 9);
    expect(pinchHint(4.5, 4)).toBeGreaterThan(1);
    expect(pinchHint(3.5, 4)).toBeLessThan(1);
    for (const s of [0.1, 1, 3.4, 5.6, 40]) {
      expect(Math.abs(pinchHint(s, 4) - 1)).toBeLessThanOrEqual(PINCH_GIVE + 1e-9);
    }
    expect(PINCH_GIVE).toBeLessThanOrEqual(0.05);
  });
});

describe("the phone box's motion", () => {
  it("takes a pinch's steps one by one, hints about the display's centre, and ends on a step", () => {
    const b = box(100, 200, 300);
    const steps: number[] = [];
    const m = new SizeMotion(
      () => false,
      (n) => {
        steps.push(n);
      },
    );
    m.attach(b.el, b.host, () => ({ x: 150, y: 120 }));
    m.begin(100, 4, 1, 8);
    expect(m.pinching).toBe(true);
    expect(b.host.style.transformOrigin).toBe("150px 120px");
    // a little spread: the hint at once, towards the fingers
    m.follow(104);
    expect(Number(b.host.style.scale)).toBeGreaterThan(1);
    // spread to 1.2: 4.8×, past 4.6: one step — its hint waits for the step's layout (never a frame early), then
    // stands on the holder
    m.follow(120);
    expect(steps).toEqual([5]);
    const early = b.host.style.scale;
    m.follow(121);
    expect(b.host.style.scale).toBe(early);
    m.after();
    const hint = Number(b.host.style.scale);
    expect(hint).toBeLessThan(1);
    expect(hint).toBeGreaterThan(1 - PINCH_GIVE);
    // on to 1.65: 6.6×, one step more for the next threshold passed
    m.follow(140);
    m.follow(165);
    expect(steps).toEqual([5, 6, 7]);
    // never a free size: the box itself is never scaled by the fingers
    expect(b.el.style.transform).toBe("");
    expect(m.end()).toBe(7);
    expect(m.pinching).toBe(false);
    // the hint let go, eased; once back, nothing of it left on the holder
    expect(b.host.style.scale).toBe("");
    expect(b.host.style.transition).toContain("scale");
    b.host.dispatchEvent(new Event("transitionend"));
    expect(b.host.style.transition).toBe("");
    expect(b.host.style.transformOrigin).toBe("");
  });

  it("ends on the size it began at where it passed no threshold", () => {
    const b = box(0, 0, 300);
    const steps: number[] = [];
    const m = new SizeMotion(
      () => false,
      (n) => {
        steps.push(n);
      },
    );
    m.attach(b.el, b.host, () => ({ x: 10, y: 10 }));
    m.begin(100, 5, 1, 8);
    m.follow(104);
    expect(m.end()).toBe(5);
    expect(steps).toEqual([]);
  });

  it("eases a change of size in from where the phone stood, the stage re-centred first", () => {
    const b = box(100, 200, 300);
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host);
    m.before();
    // laid out at the new size: twice as wide, elsewhere
    b.layout(new DOMRect(40, 120, 600, 1200));
    const order: string[] = [];
    b.animate.mockImplementation(() => {
      order.push("ease");
      return animation();
    });
    m.after(() => order.push("recentre"));
    expect(order).toEqual(["recentre", "ease"]);
    expect(b.animate).toHaveBeenCalledWith(
      [
        { transformOrigin: "0 0", transform: "translate(60px, 80px) scale(0.5)" },
        { transformOrigin: "0 0", transform: "none" },
      ],
      expect.objectContaining({ duration: 220, easing: "cubic-bezier(0.2, 0, 0, 1)" }),
    );
  });

  it("re-centres the stage once for a change it eases, and at once for one that only the window makes", () => {
    const b = box(100, 200, 300);
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host);
    const told: string[] = [];
    const layOut = (n: string) => {
      m.after(() => told.push(`${n} eased`));
      m.centre(() => told.push(`${n} at once`));
    };
    m.before();
    b.layout(new DOMRect(40, 120, 600, 1200));
    layOut("larger");
    expect(told).toEqual(["larger eased"]);
    const ease = b.animate.mock.results[0]?.value as ReturnType<typeof animation>;
    expect(ease.cancels()).toBe(0);
    expect(b.el.hasAttribute("data-easing")).toBe(true);
    // the device turned while it eases: the display is read where it is laid out
    b.layout(new DOMRect(0, 0, 200, 400));
    layOut("turned");
    expect(told).toEqual(["larger eased", "turned at once"]);
    expect(ease.cancels()).toBe(1);
    expect(b.el.hasAttribute("data-easing")).toBe(false);
  });

  it("keeps where the phone stood first over the changes that follow at once, and eases nothing without a change", () => {
    const b = box(100, 200, 300);
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host);
    // nothing taken: nothing eased
    m.after();
    expect(b.animate).not.toHaveBeenCalled();
    // the room a person changed: its changes for a while eased from where the phone stood before the first
    m.expect(500);
    expect(m.expecting).toBe(true);
    m.before();
    b.layout(new DOMRect(300, 200, 300, 600));
    m.before();
    m.after();
    expect(b.animate).toHaveBeenCalledTimes(1);
    expect((b.animate.mock.calls as unknown[][])[0]?.[0]).toEqual([
      { transformOrigin: "0 0", transform: "translate(-200px, 0px) scale(1)" },
      { transformOrigin: "0 0", transform: "none" },
    ]);
  });

  it("eases a layout the window forces while a change is expected from where the box was last drawn", () => {
    // the frames, run by hand
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => frames.push(f));
    const tick = () => {
      for (const f of frames.splice(0)) f(performance.now());
    };
    const b = box(100, 200, 300);
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host);
    // full screen turned on: its room's change laid out and eased in
    m.expect(500);
    m.before();
    b.layout(new DOMRect(60, 100, 300, 600));
    m.after();
    expect(b.animate).toHaveBeenCalledTimes(1);
    // a frame drawn on the way
    b.layout(new DOMRect(90, 180, 300, 600));
    tick();
    // the full screen it asked for: the window's layout moves the box before the stage is told
    b.layout(new DOMRect(400, 20, 280, 560));
    m.before();
    m.after();
    expect(b.animate).toHaveBeenCalledTimes(2);
    expect((b.animate.mock.calls as unknown[][])[1]?.[0]).toEqual([
      { transformOrigin: "0 0", transform: "translate(-310px, 160px) scale(1.0714285714285714)" },
      { transformOrigin: "0 0", transform: "none" },
    ]);
  });

  it("marks the box while it eases, until the ease ends or a newer one takes its place", () => {
    const b = box(100, 200, 300);
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host);
    const easing = () => b.el.hasAttribute("data-easing");
    const eased = (i: number) => b.animate.mock.results[i]?.value as ReturnType<typeof animation>;
    // the bar hidden: the phone lower in its taller room, at its size
    m.before();
    b.layout(new DOMRect(100, 222, 300, 600));
    m.after();
    expect(easing()).toBe(true);
    eased(0).finish();
    expect(easing()).toBe(false);
    // a second ease, then a third over it: the second's cancel leaves the third's mark
    m.before();
    b.layout(new DOMRect(100, 200, 300, 600));
    m.after();
    m.before();
    b.layout(new DOMRect(100, 240, 300, 600));
    m.after();
    expect(eased(1).cancels()).toBe(1);
    expect(easing()).toBe(true);
    eased(2).finish();
    expect(easing()).toBe(false);
    // a layout where the box did not move: no ease, no mark
    m.before();
    m.after();
    expect(b.animate).toHaveBeenCalledTimes(3);
    expect(easing()).toBe(false);
  });

  it("eases each part from its own place in a box that fills its stage, a drawing by what is seen of it", () => {
    const stage = box(0, 0, 734);
    const [display, key, drawing] = [box(246, 0, 242), box(680, 100, 48), box(0, 0, 734)];
    let pads = new DOMRect(10, 100, 100, 100);
    const own = ({ el }: ReturnType<typeof box>) => ({ el, box: () => el.getBoundingClientRect() });
    const m = new SizeMotion(() => false);
    m.attach(stage.el, null, undefined, () => [own(display), own(key), { el: drawing.el, box: () => pads }]);
    m.before();
    display.layout(new DOMRect(52, 0, 630, 1260));
    key.layout(new DOMRect(686, 200, 48, 96));
    pads = new DOMRect(0, 150, 50, 50);
    m.after();
    const from = (b: ReturnType<typeof box>) => (b.animate.mock.calls as unknown as object[][][])[0]?.[0]?.[0];
    expect(stage.animate).not.toHaveBeenCalled();
    expect(from(display)).toEqual({
      transformOrigin: "0 0",
      transform: `translate(194px, 0px) scale(${String(242 / 630)})`,
    });
    expect(from(key)).toEqual({ transformOrigin: "0 0", transform: "translate(-6px, -100px) scale(1)" });
    expect(from(drawing)).toEqual({ transformOrigin: "0 150px", transform: "translate(10px, -50px) scale(2)" });
    // once more, before it ended: every part's ease starts anew
    m.before();
    display.layout(new DOMRect(246, 0, 242, 484));
    m.after();
    const first = display.animate.mock.results[0]?.value as ReturnType<typeof animation>;
    expect([first.cancels(), stage.el.hasAttribute("data-easing")]).toEqual([1, true]);
  });

  it("changes at once under reduced motion: no ease, no hint", () => {
    const b = box(100, 200, 300);
    const steps: number[] = [];
    const m = new SizeMotion(
      () => true,
      (n) => {
        steps.push(n);
      },
    );
    m.attach(b.el, b.host, () => ({ x: 0, y: 0 }));
    m.before();
    b.layout(new DOMRect(40, 120, 600, 1200));
    m.after();
    expect(b.animate).not.toHaveBeenCalled();
    expect(b.el.hasAttribute("data-easing")).toBe(false);
    m.begin(100, 4, 1, 8);
    m.follow(130);
    expect(steps).toEqual([5]);
    expect(b.host.style.scale).toBe("");
  });
});
