// SPDX-License-Identifier: MPL-2.0
// The phone's size in motion: a pinch moves the phone as it stands, about the display's centre; as the fingers lift it
// eases on to the step they reached (one past each threshold, with a margin against tremor), and there it is laid out
// once, without another ease; a size or room change eases in from where the phone stood, every one the same ease, the
// box marked while it eases; none under reduced motion.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keptIn, PINCH_GIVE, PINCH_MARGIN, pinchShown, pinchStep, pinchSteps, SizeMotion } from "./sizeMotion";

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

/** The time the phone takes to where the fingers sent it, over. */
const landed = () => {
  vi.advanceTimersByTime(240);
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  document.documentElement.style.setProperty("--dur-size", "220ms");
  document.documentElement.style.setProperty("--ease-out", "cubic-bezier(0.2, 0, 0, 1)");
});

afterEach(() => {
  document.documentElement.style.removeProperty("--dur-size");
  document.documentElement.style.removeProperty("--ease-out");
  vi.restoreAllMocks();
  vi.useRealTimers();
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
    // from between two scales: either one beside it, and back to where it began
    expect([3.4, 3.7, 3.77, 3.2, 3.15].map((s) => pinchStep(s, 3.4, 2, 8))).toEqual([3.4, 3.4, 4, 3.4, 3]);
    expect([3.7, 3.6].map((s) => pinchStep(s, 4, 2, 8, 3.4))).toEqual([4, 3.4]);
    expect(pinchStep(5.6, 3.4, 2, 8)).toBe(6);
    const up = pinchStep(4.62, 4, 1, 8);
    expect(up).toBe(5);
    expect(pinchStep(4.55, up, 1, 8)).toBe(5);
    expect(pinchStep(4.45, up, 1, 8)).toBe(5);
  });

  it("stops at Fit among the whole scales, and at none that looks like it", () => {
    expect(pinchSteps(1, 4, 2, 2)).toEqual([1, 2, 3, 4]);
    expect(pinchSteps(1, 4, 2.4, 4)).toEqual([1, 2, 2.4, 3, 4]);
    // 2 is Fit but for a twentieth: left out, unless it is what is shown
    expect(pinchSteps(1, 4, 2.1, 4)).toEqual([1, 2.1, 3, 4]);
    expect(pinchSteps(1, 4, 2.1, 2)).toEqual([1, 2, 2.1, 3, 4]);
    // the largest stays, however near
    expect(pinchSteps(1, 4, 3.8, 4)).toEqual([1, 2, 3, 3.8, 4]);
    // 1 shows a fit below it
    expect(pinchSteps(0.7, 3, 0.7, 3)).toEqual([0.7, 2, 3]);
    // closed from 4x to a little under Fit, or to a little over it: Fit
    expect([2.4, 2.1, 2].map((s) => pinchStep(s, 4, 1, 4, 2.1))).toEqual([2.1, 2.1, 2.1]);
  });

  it("moves with two fingers until its own edge is at the glass's, and one that is seen whole stays where it is", () => {
    const glass = { at: 10, long: 100 };
    const kept = (box: { at: number; long: number }, held: number, k: number, by: number) =>
      keptIn(box, glass, 60, held, k, by);
    // twice as long as the glass, its middle in the middle: 50 each way
    const long = { at: -40, long: 200 };
    expect([30, 50, 70, -70].map((by) => kept(long, 60, 1, by))).toEqual([30, 50, 50, -50]);
    // shown twice as large about the middle: 150 each way
    expect([140, 170].map((by) => kept(long, 60, 2, by))).toEqual([140, 150]);
    // half as long as the glass, in the middle: it stays there, and so it does larger, until it is as long
    const short = { at: 35, long: 50 };
    expect([20, -40].map((by) => kept(short, 60, 1, by))).toEqual([0, 0]);
    expect(kept(short, 35, 2, 9)).toBe(-25);
    expect(kept(short, 35, 3, -30)).toBe(-30);
    // made smaller at its end, its other end comes no further in than the glass's
    expect(kept(long, 10, 0.6, 0)).toBe(10);
    // laid out a part of a pixel off: no jump as the fingers take it
    expect(kept({ at: 35.25, long: 50 }, 60, 1, 0)).toBe(0);
  });

  it("shows the phone as large as the fingers have it, a few percent past the smallest and the largest, never more", () => {
    for (const base of [1, 2, 5, 8]) {
      expect(pinchShown(base, base, 1, 8)).toBe(1);
      expect(pinchShown(3, base, 1, 8)).toBeCloseTo(3 / base, 9);
      expect(pinchShown(8.4, base, 1, 8)).toBeGreaterThan(8 / base);
      expect(pinchShown(80, base, 1, 8)).toBeLessThanOrEqual((8 / base) * (1 + PINCH_GIVE));
      expect(pinchShown(0.9, base, 1, 8)).toBeLessThan(1 / base);
      expect(pinchShown(0.01, base, 1, 8)).toBeGreaterThanOrEqual((1 / base) * (1 - PINCH_GIVE));
    }
  });
});

describe("the phone box's motion", () => {
  /** A phone whose display is all of its box, `times` its size at first, drawn as its holder shows it, laid out at a step
   *  `off` px from there; what it is told. */
  function phone(times: number, off = 0) {
    const b = box(100, 200, 100 * times);
    const steps: (number | "fit")[] = [];
    let laid = new DOMRect(100, 200, 100 * times, 200 * times);
    b.el.getBoundingClientRect = () => {
      const k = Number(b.host.style.scale || 1);
      const [x, y] = [laid.x + laid.width / 2, laid.y + laid.height / 2];
      return new DOMRect(x - (laid.width * k) / 2, y - (laid.height * k) / 2, laid.width * k, laid.height * k);
    };
    const m: SizeMotion = new SizeMotion(
      () => false,
      (n) => {
        steps.push(n);
        // the store's change: told, laid out about the same middle
        m.before();
        const [x, y] = [laid.x + laid.width / 2, laid.y + laid.height / 2];
        const w = 100 * Number(n);
        laid = new DOMRect(x - w / 2 + off, y - w, w, 2 * w);
        m.after();
      },
    );
    m.attach(b.el, b.host, () => ({ x: 150, y: 120, w: 100, h: 50 }));
    return { b, m, steps };
  }
  const HELD = ["scale", "translate", "transition", "transform-origin", "will-change"];

  it("moves the phone as it stands while the fingers are down, eases it on to their step and lays it out there, once", () => {
    const { b, m, steps } = phone(4);
    m.attach(b.el, b.host, () => ({ x: 200, y: 400, w: 400, h: 800 }));
    m.begin(88, 4, 1, 8);
    expect(m.pinching).toBe(true);
    expect(b.host.style.transformOrigin).toBe("200px 400px");
    // a layer of its own, the stage's dither hidden with it
    expect(b.host.style.willChange).toBe("transform");
    expect(b.el.hasAttribute("data-easing")).toBe(true);
    // spread to 1.2, 1.4 and 1.65 of the distance: 6.6x, three steps on, and none laid out
    for (const d of [104, 120, 140, 165]) {
      m.follow(d);
      expect(Number(b.host.style.scale)).toBeCloseTo(d / 100, 9);
    }
    expect(m.end()).toBe(7);
    expect(m.pinching).toBe(false);
    // on to 7x, still that layer, and nothing laid out yet
    expect(steps).toEqual([]);
    expect(Number(b.host.style.scale)).toBeCloseTo(7 / 4, 9);
    expect(b.host.style.transition).toContain("scale var(--dur-size)");
    expect(b.host.style.willChange).toBe("transform");
    landed();
    expect(steps).toEqual([7]);
    // it stands there: no second ease, nothing left on the holder
    expect(b.animate).not.toHaveBeenCalled();
    for (const k of HELD) expect(b.host.style.getPropertyValue(k), k).toBe("");
    expect(b.el.hasAttribute("data-easing")).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("lets only what keeps its own size come to it once the phone is laid out where it was shown", () => {
    const b = box(100, 200, 300);
    const sign = box(80, 300, 16);
    sign.el.setAttribute("data-own-place", "");
    b.el.append(sign.el);
    const m = new SizeMotion(
      () => false,
      () => {
        // shown twice as large with the phone, and laid out at its own size
        b.layout(new DOMRect(-50, -100, 600, 1200));
        sign.layout(new DOMRect(-90, 100, 32, 64));
        m.before(true);
        sign.layout(new DOMRect(-70, 120, 16, 32));
        m.after();
      },
    );
    m.attach(b.el, b.host);
    m.begin(100, 4, 1, 8);
    m.follow(220);
    m.end();
    landed();
    expect(b.animate).not.toHaveBeenCalled();
    expect(sign.animate).toHaveBeenCalledTimes(1);
    const [frames] = sign.animate.mock.calls[0] as unknown as [{ translate: string; scale: string }[]];
    expect(frames).toEqual([
      { translate: "-12.00px -4.00px", scale: "2.0000 2.0000" },
      { translate: "0px 0px", scale: "1.0000 1.0000" },
    ]);
  });

  it("is eased the rest of the way where its layout is elsewhere than the fingers sent it", () => {
    const { b, m, steps } = phone(4, 30);
    m.attach(b.el, b.host, () => ({ x: b.el.getBoundingClientRect().width / 2, y: 0, w: 10, h: 10 }));
    m.begin(88, 4, 1, 8);
    m.follow(130);
    m.end();
    landed();
    expect(steps).toEqual([5]);
    expect(b.animate).toHaveBeenCalledTimes(1);
    expect(b.el.hasAttribute("data-easing")).toBe(true);
    (b.animate.mock.results[0]?.value as ReturnType<typeof animation>).finish();
    expect(b.el.hasAttribute("data-easing")).toBe(false);
  });

  it("eases back to the size it began at where the fingers passed no threshold, or its step is never laid out", () => {
    const b = box(0, 0, 300);
    const steps: (number | "fit")[] = [];
    const m = new SizeMotion(
      () => false,
      (n) => {
        steps.push(n);
      },
    );
    m.attach(b.el, b.host, () => ({ x: 10, y: 10, w: 20, h: 10 }));
    const back = () => {
      expect(b.host.style.scale).toBe("");
      expect(b.host.style.transition).toContain("scale");
      landed();
      expect(b.host.getAttribute("style") ?? "").toBe("");
      expect(b.el.hasAttribute("data-easing")).toBe(false);
    };
    m.begin(88, 5, 1, 8);
    m.follow(104);
    expect(m.end()).toBe(5);
    back();
    expect(steps).toEqual([]);
    m.begin(88, 5, 1, 8);
    m.follow(130);
    expect(m.end()).toBe(6);
    landed();
    expect(steps).toEqual([6]);
    expect(Number(b.host.style.scale)).toBeCloseTo(1.2, 9);
    vi.advanceTimersByTime(250);
    back();
    expect(b.animate).not.toHaveBeenCalled();
  });

  it("lays its step out at once for fingers that come again before it is there, and they begin from it", () => {
    const { b, m, steps } = phone(4);
    m.begin(88, 4, 1, 8);
    m.follow(130);
    m.end();
    m.begin(100, 4, 1, 8);
    expect(steps).toEqual([5]);
    expect(m.pinching).toBe(false);
    expect(b.host.getAttribute("style") ?? "").toBe("");
    // the next move of theirs, from what is laid out
    m.begin(100, 5, 1, 8);
    expect(m.pinching).toBe(true);
    landed();
    expect(steps).toEqual([5]);
    // on its way back to the size it had, it is there at once
    m.follow(120);
    m.end();
    m.begin(100, 5, 1, 8);
    expect(m.pinching).toBe(true);
  });

  it("has its step laid out after a layout that comes before it is there", () => {
    const { b, m, steps } = phone(4);
    m.begin(88, 4, 1, 8);
    m.follow(130);
    m.end();
    // the window's own
    m.after();
    expect(steps).toEqual([5]);
    expect(b.host.getAttribute("style") ?? "").toBe("");
    landed();
    expect(steps).toEqual([5]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("stands where the fingers sent it, whatever place was taken for a layout that never came", () => {
    const { b, m, steps } = phone(4);
    m.begin(88, 4, 1, 8);
    m.follow(180);
    // the bar goes under the fingers: laid out, then told once more with nothing to lay out
    m.expect(500);
    m.before();
    m.after();
    m.before();
    b.animate.mockClear();
    m.begin(88, 4, 1, 8);
    m.before();
    m.follow(130);
    m.end();
    landed();
    expect(steps).toEqual([5]);
    expect(b.animate).not.toHaveBeenCalled();
    expect(b.host.getAttribute("style") ?? "").toBe("");
  });

  it("forgets a place taken for a layout that never came as the change is over, and as fingers take the phone", () => {
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => frames.push(f));
    let now = 1000;
    vi.spyOn(performance, "now").mockImplementation(() => now);
    const b = box(100, 200, 300);
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host);
    m.expect(500);
    m.before();
    now += 600;
    for (const f of frames.splice(0)) f(now);
    b.layout(new DOMRect(40, 20, 200, 400));
    m.after();
    expect(b.animate).not.toHaveBeenCalled();
    m.expect(500);
    m.before();
    m.begin(100, 2, 1, 8);
    b.layout(new DOMRect(100, 200, 300, 600));
    m.after();
    expect(b.animate).not.toHaveBeenCalled();
  });

  it("lays the phone over the place its display was shown at, whatever stands beside the phone in its box", () => {
    // the display 100 x 50 at 1x, and beside the phone 40 px that stay as they are at every size
    const b = box(100, 200, 240);
    let display = { x: 140, y: 125, w: 100, h: 50 };
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host, () => display);
    m.before();
    b.layout(new DOMRect(0, 100, 440, 880));
    display = { x: 240, y: 225, w: 200, h: 100 };
    m.after();
    // half as large, the display's centre from 240, 325 to 240, 325: the box begins 120 px right of it and 112.5 below
    const [frames] = b.animate.mock.calls[0] as unknown as [Keyframe[]];
    expect(frames[0]?.transform).toBe("translate(120px, 112.5px) scale(0.5)");
    // another display on top (a phone closed over it): the box's own place
    m.before();
    b.layout(new DOMRect(10, 100, 220, 440));
    display = { x: 110, y: 60, w: 60, h: 60 };
    m.after();
    const [others] = b.animate.mock.calls[1] as unknown as [Keyframe[]];
    expect(others[0]?.transform).toBe("translate(-10px, 0px) scale(2)");
  });

  it("eases what has a place of its own from there, at its own size, whatever the box round it does", () => {
    // a drawn phone from 1x to 2x: its display twice as wide, its case less, the sign beside it as it is, and the lid's
    // button beside the box; one more sign that comes with the new size
    const b = box(100, 200, 240);
    const part = (x: number, y: number, w: number, h: number, within = b.el) => {
      const p = box(0, 0, 0);
      p.el.setAttribute("data-own-place", "");
      p.layout(new DOMRect(x, y, w, h));
      within.append(p.el);
      return p;
    };
    const [display, frame, sign, lid] = [
      { x: 140, y: 125, w: 100, h: 50 },
      part(120, 200, 200, 338),
      part(80, 300, 16, 16),
      part(330, 340, 24, 48, b.host),
    ];
    const m = new SizeMotion(() => false);
    m.attach(b.el, b.host, () => display);
    m.before(true);
    b.layout(new DOMRect(0, 100, 440, 880));
    Object.assign(display, { x: 240, y: 225, w: 200, h: 100 });
    frame.layout(new DOMRect(51.6, 120, 336.8, 610));
    sign.layout(new DOMRect(20, 310, 16, 16));
    lid.layout(new DOMRect(400, 380, 24, 48));
    const later = part(20, 500, 16, 16);
    m.after();
    // the display over its old place: the box half as large, from 120, 212.5
    const seen = (p: ReturnType<typeof box>, within = true) => {
      const [frames, timing] = p.animate.mock.calls[0] as unknown as [{ translate: string; scale: string }[], object];
      expect(timing).toEqual({ duration: 220, easing: "cubic-bezier(0.2, 0, 0, 1)" });
      const now = p.el.getBoundingClientRect();
      return frames.map(({ translate, scale }, i) => {
        const way = i / (frames.length - 1);
        const s = within ? 0.5 + 0.5 * way : 1;
        const [left, top] = within ? [120 * (1 - way), 100 + 112.5 * (1 - way)] : [0, 0];
        const [from, to] = within ? [0, 100] : [0, 0];
        const [tx = 0, ty = 0] = translate.split(" ").map(Number.parseFloat);
        const [sx = 0, sy = 0] = scale.split(" ").map(Number);
        const x = left + s * (now.left + now.width / 2 - from + tx);
        const y = top + s * (now.top + now.height / 2 - to + ty);
        return [x, y, now.width * s * sx, now.height * s * sy];
      });
    };
    const along = (from: readonly number[], to: readonly number[], n: number) =>
      Array.from({ length: n }, (_, i) => from.map((v, k) => v + (((to[k] ?? 0) - v) * i) / (n - 1)));
    const near = (got: number[][], want: number[][]) => {
      expect(got).toHaveLength(want.length);
      got.forEach((at, i) => {
        at.forEach((v, k) => {
          expect(Math.abs(v - (want[i]?.[k] ?? NaN)), `${String(i)}.${String(k)}`).toBeLessThan(0.05);
        });
      });
    };
    near(seen(frame), along([220, 369, 200, 338], [220, 425, 336.8, 610], 17));
    near(seen(sign), along([88, 308, 16, 16], [28, 318, 16, 16], 17));
    near(seen(lid, false), along([342, 364, 24, 48], [412, 404, 24, 48], 2));
    // from where the smaller box has its place
    near(seen(later), along([134, 416.5, 16, 16], [28, 508, 16, 16], 17));
    // what goes as the box does is eased with it alone
    m.before();
    b.layout(new DOMRect(30, 100, 440, 880));
    frame.layout(new DOMRect(81.6, 120, 336.8, 610));
    m.after();
    expect([b.animate, frame.animate, sign.animate].map((f) => f.mock.calls.length)).toEqual([2, 1, 2]);
  });

  it("ends a pinch at a layout the window makes under the fingers, and takes another from there", () => {
    const b = box(100, 200, 300);
    const steps: (number | "fit")[] = [];
    const m = new SizeMotion(
      () => false,
      (n) => {
        steps.push(n);
      },
    );
    m.attach(b.el, b.host, () => ({ x: 10, y: 10, w: 20, h: 10 }));
    m.begin(88, 4, 1, 8);
    m.follow(150);
    // the phone turned: laid out anew, at the size it has there
    b.layout(new DOMRect(40, 20, 200, 400));
    m.after();
    expect(m.pinching).toBe(false);
    expect(b.host.getAttribute("style") ?? "").toBe("");
    expect(b.el.hasAttribute("data-easing")).toBe(false);
    expect(b.animate).not.toHaveBeenCalled();
    m.follow(170);
    expect(b.host.style.scale).toBe("");
    expect(m.end()).toBeNull();
    expect(steps).toEqual([]);
    // the fingers, still down
    m.begin(158, 2, 1, 8);
    m.follow(340);
    expect(Number(b.host.style.scale)).toBeCloseTo(2, 9);
    expect(m.end()).toBe(4);
    landed();
    expect(steps).toEqual([4]);
  });

  it("goes with the two fingers where they hold the display, laid out as they lift, larger or only moved", () => {
    const b = box(100, 200, 300);
    const said: string[] = [];
    const m: SizeMotion = new SizeMotion(
      () => false,
      (n) => {
        said.push(`step ${String(n)}`);
        m.before();
        b.layout(new DOMRect(40, 100, 400, 800));
        m.after();
      },
    );
    let from = { x: 0, y: 0 };
    m.attach(b.el, b.host, undefined, null, {
      takes: (mid) => (from = mid),
      // no further than 15 px where it is shown a third larger
      moved: (mid, k) => ({ x: Math.min(mid.x - from.x, k === 4 / 3 ? 15 : 99), y: mid.y - from.y }),
      lays: () => said.push("lays"),
    });
    m.begin(88, 3, 2, 8, { x: 70, y: 50 });
    expect(b.host.style.transformOrigin).toBe("70px 50px");
    m.follow(140, { x: 90, y: 45 });
    expect(Number(b.host.style.scale)).toBeCloseTo(1.4, 9);
    expect([b.host.style.translate, said]).toEqual(["20px -5px", []]);
    expect(m.end()).toBe(4);
    // eased to where it goes at that step
    expect([b.host.style.translate, said]).toEqual(["15px -5px", []]);
    landed();
    expect(said.splice(0)).toEqual(["step 4"]);
    expect(b.host.getAttribute("style") ?? "").toBe("");
    // moved alone: scrolled there, and eased over what the frame has not
    b.animate.mockClear();
    m.begin(100, 4, 2, 8, { x: 70, y: 50 });
    m.follow(101, { x: 130, y: 50 });
    b.layout(new DOMRect(100, 100, 400, 800));
    expect(m.end()).toBe(4);
    landed();
    expect(said).toEqual(["lays"]);
    expect(b.host.getAttribute("style") ?? "").toBe("");
    expect(b.el.hasAttribute("data-easing")).toBe(false);
  });

  it("is only moved until the fingers' distance has changed, then follows it to the end, and names Fit", () => {
    const b = box(100, 200, 300);
    const said: (number | "fit")[] = [];
    const lays = vi.fn();
    const m: SizeMotion = new SizeMotion(
      () => false,
      (n) => {
        said.push(n);
        m.before();
        b.layout(new DOMRect(40, 100, 400, 800));
        m.after(() => {
          throw new Error("the fingers have the place");
        });
      },
    );
    m.attach(b.el, b.host, undefined, null, { takes: (mid) => mid, moved: (mid) => ({ x: mid.x - 70, y: 0 }), lays });
    m.begin(100, 4, 1, 8, { x: 70, y: 50 }, 2.1);
    const scales = [105, 92, 111, 112, 114, 112, 105].map((d, i) => {
      m.follow(d, { x: 80 + i, y: 50 });
      return b.host.style.scale === "" ? 1 : Number(b.host.style.scale);
    });
    // from the twelfth pixel on, without a jump, and back past where it began
    expect(scales.slice(0, 4)).toEqual([1, 1, 1, 1]);
    expect(scales.slice(4)).toEqual([114 / 112, 1, 105 / 112]);
    expect(b.host.style.translate).toBe("16px 0px");
    m.follow(60, { x: 80, y: 50 });
    expect(m.end()).toBe(2.1);
    landed();
    expect(said).toEqual(["fit"]);
    expect(lays).toHaveBeenCalledTimes(1);
  });

  it("comes back to Fit from a larger size, however close the fingers, and smaller by another pinch", () => {
    const b = box(100, 200, 300);
    const said: (number | "fit")[] = [];
    const m = new SizeMotion(
      () => false,
      (n) => {
        said.push(n);
        m.after();
      },
    );
    m.attach(b.el, b.host, () => ({ x: 10, y: 10, w: 20, h: 10 }));
    const pinch = (from: number, d: number) => {
      m.begin(170, from, 1, 8, null, 2.4);
      m.follow(d);
      m.end();
      landed();
      return said.splice(0);
    };
    expect(pinch(4, 45)).toEqual(["fit"]);
    expect(pinch(2.4, 45)).toEqual([1]);
    expect(pinch(2, 45)).toEqual([1]);
    expect(pinch(1, 520)).toEqual([3]);
  });

  it("scrolls the display after the fingers under reduced motion, a step at once", () => {
    const b = box(100, 200, 300);
    const said: string[] = [];
    const m = new SizeMotion(
      () => true,
      (n) => said.push(`step ${String(n)}`),
    );
    m.attach(b.el, b.host, undefined, null, {
      takes: (mid) => mid,
      moved: () => ({ x: 9, y: 9 }),
      lays: () => said.push("lays"),
    });
    m.begin(88, 3, 2, 8, { x: 70, y: 50 });
    m.follow(100, { x: 90, y: 45 });
    m.follow(150, { x: 90, y: 45 });
    expect(m.end()).toBe(4);
    expect(said).toEqual(["lays", "step 4"]);
    expect(b.host.getAttribute("style") ?? "").toBe("");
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

  it("moves the display alone over keys that go elsewhere, and says so", () => {
    const [stage, display, key] = [box(0, 0, 734), box(246, 0, 242), box(680, 100, 48)];
    const own = ({ el }: ReturnType<typeof box>) => ({ el, box: () => el.getBoundingClientRect() });
    const m = new SizeMotion(() => false);
    m.attach(stage.el, null, undefined, () => [{ ...own(display), display: true }, own(key)]);
    const eased = () => [display.animate.mock.calls.length, key.animate.mock.calls.length];
    m.before(false, true);
    display.layout(new DOMRect(52, 0, 630, 1260));
    key.layout(new DOMRect(300, 330, 48, 96));
    m.after();
    expect([eased(), stage.el.getAttribute("data-easing")]).toEqual([[1, 0], "display"]);
    // the next change of the room moves both again
    m.before();
    display.layout(new DOMRect(60, 0, 600, 1200));
    key.layout(new DOMRect(290, 330, 48, 96));
    m.after();
    expect([eased(), stage.el.getAttribute("data-easing")]).toEqual([[2, 1], ""]);
  });

  it("moves the display alone at a size chosen, and each part as the room changes, or both do", () => {
    const [display, key] = [box(100, 0, 200), box(680, 100, 48)];
    const own = ({ el }: ReturnType<typeof box>) => ({ el, box: () => el.getBoundingClientRect() });
    const m = new SizeMotion(() => false);
    m.attach(display.el, null, undefined, () => [own(display), own(key)]);
    const eased = () => [display.animate.mock.calls.length, key.animate.mock.calls.length];
    m.before(true);
    display.layout(new DOMRect(0, 0, 400, 800));
    key.layout(new DOMRect(690, 100, 48, 96));
    m.after();
    expect(eased()).toEqual([1, 0]);
    m.before();
    display.layout(new DOMRect(100, 0, 200, 400));
    key.layout(new DOMRect(680, 100, 48, 96));
    m.after();
    expect(eased()).toEqual([2, 1]);
    m.before(true);
    m.before();
    display.layout(new DOMRect(0, 0, 400, 800));
    key.layout(new DOMRect(690, 100, 48, 96));
    m.after();
    expect(eased()).toEqual([3, 2]);
  });

  it("changes at once under reduced motion: no ease, each of a pinch's steps laid out, the phone not after the fingers", () => {
    const b = box(100, 200, 300);
    const steps: (number | "fit")[] = [];
    const m = new SizeMotion(
      () => true,
      (n) => {
        steps.push(n);
      },
    );
    m.attach(b.el, b.host, () => ({ x: 0, y: 0, w: 20, h: 10 }));
    m.before();
    b.layout(new DOMRect(40, 120, 600, 1200));
    m.after();
    expect(b.animate).not.toHaveBeenCalled();
    expect(b.el.hasAttribute("data-easing")).toBe(false);
    m.begin(88, 4, 1, 8);
    m.follow(130);
    expect(steps).toEqual([5]);
    expect(b.host.style.scale).toBe("");
  });
});
