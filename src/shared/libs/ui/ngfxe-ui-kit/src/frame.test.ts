// SPDX-License-Identifier: MPL-2.0
// The page's frame: when it is turned (by the phone's hold, the window, the pointer, the keyboard, the person's word) and
// to which side (the device's sensor),
// its size in whole device pixels, boxes and points in the page's directions both ways and back, the browser's own
// numbers where it is not turned, what it leaves on the root, and that a follower hears of each change once.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, render } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  askFrame,
  atSwipeEdge,
  boxOf,
  elementAt,
  footSaid,
  frameNow,
  heldTurn,
  iosHomeScreenApp,
  keepFrame,
  laidBoxOf,
  laidNow,
  laidPointOf,
  laidStyle,
  layOn,
  onFrame,
  pageTurn,
  pageZoomed,
  pointOf,
  sideNow,
  TURN_BELOW,
  turnedBox,
  turnedPoint,
  UPRIGHT,
  useFrame,
  USUAL,
  wholePixels,
  windowHeight,
  windowPoint,
} from "./frame";
import { QUERIES } from "./layout";
import type { Way } from "./turn";

const RIGHT = { ...UPRIGHT, hold: "right" } as const;
const phone = { width: 390, height: 844, finger: true, glass: 390 };

describe("how what is held lies", () => {
  it("is a quarter by the side the device is on, for a phone held to the right, on an upright phone's window under a finger", () => {
    expect(heldTurn(phone, RIGHT, 90)).toBe(90);
    expect(heldTurn(phone, RIGHT, -90)).toBe(-90);
    expect(heldTurn(phone, UPRIGHT, 90)).toBe(0);
  });

  it("is as the window does once the system has turned that", () => {
    for (const side of [90, -90] as const) {
      expect(heldTurn({ ...phone, width: 844, height: 390 }, RIGHT, side)).toBe(0);
      expect(heldTurn({ ...phone, height: 390 }, RIGHT, side)).toBe(0);
    }
  });

  it("is upright under a mouse, in a wide window, and where the person wants it so", () => {
    expect(heldTurn({ ...phone, finger: false }, RIGHT, USUAL)).toBe(0);
    expect(heldTurn({ ...phone, width: 768, height: 1024, glass: 768 }, RIGHT, USUAL)).toBe(0);
    expect(heldTurn(phone, { ...RIGHT, upright: true }, USUAL)).toBe(0);
  });

  it("is upright in a narrow window on a tablet's glass", () => {
    expect(heldTurn({ ...phone, glass: 820 }, RIGHT, USUAL)).toBe(0);
    expect(heldTurn({ ...phone, glass: 0 }, RIGHT, USUAL)).toBe(USUAL);
  });

  it("keeps the page in a phone-shaped window's class, every width either way", () => {
    // the height under which a window under a finger is phone-shaped
    expect(QUERIES.phone).toContain(`(max-height: ${TURN_BELOW - 0.02}px) and (pointer: coarse)`);
    for (let width = 320; width <= 1920; width += 1) {
      const turn = heldTurn({ width, height: 2000, finger: true, glass: 0 }, RIGHT, USUAL);
      expect(turn).toBe(width < TURN_BELOW ? USUAL : 0);
    }
  });
});

describe("the page's turn", () => {
  it("is with what is held once the device is known to be on its side, by its sensor or the person", () => {
    expect([0, 90].map((way) => pageTurn(90, RIGHT, way as Way))).toEqual([0, 90]);
    expect(pageTurn(90, { ...RIGHT, turned: true }, 0)).toBe(90);
    expect(pageTurn(90, { ...RIGHT, follow: false }, 90)).toBe(0);
    expect(pageTurn(0, { ...RIGHT, turned: true }, 90)).toBe(0);
  });

  it("is none over the system's keyboard", () => {
    expect(pageTurn(90, { ...RIGHT, typing: true, turned: true }, 90)).toBe(0);
  });
});

describe("the device's foot on a page the system turned", () => {
  const wide = { width: 932, height: 366, finger: true };

  it("is at the right with the device's top to the left, and the other way round", () => {
    expect([90, 270].map((angle) => footSaid(0, wide, angle))).toEqual(["right", "left"]);
  });

  it("is not said on a page that stands or turned itself, under a mouse, or where the browser gives no angle", () => {
    expect(footSaid(0, { ...wide, width: 430, height: 932 }, 90)).toBeNull();
    expect(footSaid(90, wide, 90)).toBeNull();
    expect(footSaid(0, { ...wide, finger: false }, 90)).toBeNull();
    for (const angle of [undefined, 0, 180]) expect(footSaid(0, wide, angle)).toBeNull();
  });
});

describe("a turned page's box and points", () => {
  const right = { turn: 90, width: 390, height: 844 } as const;
  const left = { turn: -90, width: 390, height: 844 } as const;

  it("has the page's head at the window's right edge and its left end at the top, the device's top to the left", () => {
    expect(turnedPoint(390, 0, right)).toEqual({ x: 0, y: 0 });
    expect(turnedPoint(390, 844, right)).toEqual({ x: 844, y: 0 });
    expect(turnedPoint(0, 0, right)).toEqual({ x: 0, y: 390 });
    expect(turnedBox({ left: 10, right: 30, top: 700, bottom: 744 }, right)).toEqual({
      x: 700,
      y: 360,
      width: 44,
      height: 20,
    });
  });

  it("has the page's head at the window's left edge and its left end at the foot, the device's top to the right", () => {
    expect(turnedPoint(0, 844, left)).toEqual({ x: 0, y: 0 });
    expect(turnedPoint(0, 0, left)).toEqual({ x: 844, y: 0 });
    expect(turnedPoint(390, 844, left)).toEqual({ x: 0, y: 390 });
    expect(turnedBox({ left: 10, right: 30, top: 700, bottom: 744 }, left)).toEqual({
      x: 100,
      y: 10,
      width: 44,
      height: 20,
    });
  });

  it("fills its window, and every point comes back to its place", () => {
    for (const win of [right, left]) {
      expect(turnedBox({ left: 0, right: 390, top: 0, bottom: 844 }, win)).toEqual({
        x: 0,
        y: 0,
        width: 844,
        height: 390,
      });
      const { x, y } = turnedPoint(12, 34, win);
      expect(windowPoint(x, y, win)).toEqual({ x: 12, y: 34 });
    }
  });

  it("is moved by whole device pixels", () => {
    expect(wholePixels(844, 3)).toBe(844);
    // 844.19 px at 2.625 device pixels each is 2216 of them
    expect(wholePixels(844.19, 2.625) * 2.625).toBeCloseTo(2216, 9);
    expect(wholePixels(844.4, 0)).toBe(844);
  });
});

describe("the window's height", () => {
  it("is the dynamic viewport's in a browser, and in any app but iOS's home-screen one", () => {
    expect(windowHeight({ iosApp: false, screen: { width: 393, height: 852 }, landscape: false })).toBe("100dvh");
    // a screen that says nothing: the viewport's
    expect(windowHeight({ iosApp: true, screen: { width: 0, height: 0 }, landscape: false })).toBe("100dvh");
  });

  it("is the screen's own height in iOS's home-screen app: its long side upright, its short side turned", () => {
    expect(windowHeight({ iosApp: true, screen: { width: 393, height: 852 }, landscape: false })).toBe("852px");
    expect(windowHeight({ iosApp: true, screen: { width: 393, height: 852 }, landscape: true })).toBe("393px");
    // whichever way the screen reports itself
    expect(windowHeight({ iosApp: true, screen: { width: 852, height: 393 }, landscape: false })).toBe("852px");
  });

  it("knows iOS's home-screen app by iOS's own word", () => {
    expect(iosHomeScreenApp({ standalone: true } as unknown as Navigator)).toBe(true);
    expect(iosHomeScreenApp({ standalone: false } as unknown as Navigator)).toBe(false);
    expect(iosHomeScreenApp({} as Navigator)).toBe(false);
  });
});

/** The document's window as a phone's: its size, and whether a finger is its primary pointer. */
function windowOf(width: number, height: number, finger = true): void {
  const root = document.documentElement;
  Object.defineProperty(root, "clientWidth", { configurable: true, value: width });
  Object.defineProperty(root, "clientHeight", { configurable: true, value: height });
  root.getBoundingClientRect = () => new DOMRect(0, 0, width, height);
  vi.stubGlobal("screen", { width, height });
  vi.stubGlobal("matchMedia", (q: string) => ({
    matches: q === "(pointer: coarse)" ? finger : q === "(orientation: landscape)" ? width > height : false,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
}

/** An event of the document's or the window's at `at`, ms. */
function event(type: string, at: number, fields: object = {}): Event {
  const e = Object.assign(new Event(type), fields);
  Object.defineProperty(e, "timeStamp", { value: at });
  return e;
}

/** The device's sensor says for long enough, a second, that it lies so. */
function lies(beta: number, gamma: number, at = 0): void {
  for (let t = at; t <= at + 1000; t += 50) window.dispatchEvent(event("deviceorientation", t, { beta, gamma }));
}

describe("a page kept in its frame", () => {
  let off: (() => void) | null = null;
  const root = document.documentElement;
  const at = (name: string) => root.style.getPropertyValue(name);

  beforeEach(() => {
    windowOf(390, 844);
    off = keepFrame();
  });
  afterEach(() => {
    cleanup();
    // the page keeps its side for its life
    layOn(USUAL);
    askFrame(UPRIGHT);
    off?.();
    off = null;
    vi.unstubAllGlobals();
    root.removeAttribute("style");
    for (const name of ["clientWidth", "clientHeight", "getBoundingClientRect"]) Reflect.deleteProperty(root, name);
  });

  it("is the window's while no phone is held to the right, and leaves nothing but the window's height", () => {
    expect(frameNow()).toEqual({ turn: 0, laid: 0, foot: "bottom", width: 390, height: 844 });
    expect(root.dataset.turned).toBeUndefined();
    expect(at("--window-h")).toBe("100dvh");
    expect(root.style.length).toBe(1);
  });

  it("gives the browser's own box and point while it is not turned", () => {
    const box = new DOMRect(1.25, 2.5, 3.75, 4);
    expect(boxOf({ getBoundingClientRect: () => box })).toBe(box);
    expect(pointOf({ clientX: 7.5, clientY: 9.25 })).toEqual({ x: 7.5, y: 9.25 });
  });

  it("stands while what is held lies on it, the browser's boxes and points in the directions of each", () => {
    askFrame({ hold: "right" });
    expect(frameNow()).toEqual({ turn: 0, laid: 90, foot: "bottom", width: 390, height: 844 });
    expect(root.dataset.turned).toBeUndefined();
    expect(laidNow()).toEqual({ turn: 90, foot: "right", width: 844, height: 390 });
    const el = { getBoundingClientRect: () => new DOMRect(10, 700, 20, 44) };
    const of = (b: DOMRect) => [b.left, b.top, b.width, b.height];
    expect([of(boxOf(el)), of(laidBoxOf(el))]).toEqual([
      [10, 700, 20, 44],
      [700, 360, 44, 20],
    ]);
    const e = { clientX: 30, clientY: 700 };
    expect([pointOf(e), laidPointOf(e)]).toEqual([
      { x: 30, y: 700 },
      { x: 700, y: 360 },
    ]);
    // the same once the page lies there with it
    askFrame({ turned: true });
    expect([frameNow().turn, frameNow().laid, laidNow()]).toEqual([
      90,
      0,
      { turn: 0, foot: "right", width: 844, height: 390 },
    ]);
    expect([of(boxOf(el)), of(laidBoxOf(el))]).toEqual([
      [700, 360, 44, 20],
      [700, 360, 44, 20],
    ]);
  });

  it("puts what is held in its room by one box", () => {
    expect(laidStyle(0, { width: 390, height: 800 })).toEqual({ inset: "0" });
    expect(laidStyle(-90, { width: 390, height: 800 })).toMatchObject({
      width: "800px",
      height: "390px",
      transform: "matrix(0, -1, 1, 0, 0, 800)",
    });
  });

  it("turns with a device on its side and back, saying its size and its transform", () => {
    askFrame({ hold: "right", turned: true });
    expect(frameNow()).toEqual({ turn: 90, laid: 0, foot: "right", width: 844, height: 390 });
    expect(root.dataset.turned).toBe("right");
    expect([at("--turned-w"), at("--turned-h")]).toEqual(["844px", "390px"]);
    expect(at("--turned")).toBe("matrix(0, 1, -1, 0, 390, 0)");
    // it stands for the keyboard alone, and says so
    askFrame({ typing: true });
    expect(frameNow()).toEqual({ turn: 0, laid: 90, foot: "bottom", width: 390, height: 844, raised: true });
    expect(root.dataset.turned).toBeUndefined();
    expect(at("--turned")).toBe("");
    // stood up meanwhile: no longer for the keyboard
    askFrame({ turned: false });
    expect(frameNow()).toEqual({ turn: 0, laid: 90, foot: "bottom", width: 390, height: 844 });
  });

  it("goes by how the device is held, live, and says so once", () => {
    askFrame({ hold: "right" });
    const heard = vi.fn();
    const stop = onFrame(heard);
    lies(0, 90);
    expect(frameNow()).toEqual({ turn: -90, laid: 0, foot: "left", width: 844, height: 390 });
    expect(root.dataset.turned).toBe("left");
    expect(at("--turned")).toBe("matrix(0, -1, 1, 0, 0, 844)");
    expect(heard).toHaveBeenCalledTimes(1);
    // flat on a table: as it was
    lies(0, 0, 2000);
    expect(frameNow().turn).toBe(-90);
    // stood up: the page stands, and what is held stays on that side
    lies(80, 0, 4000);
    expect([frameNow().turn, frameNow().laid]).toEqual([0, -90]);
    lies(0, -90, 6000);
    expect(frameNow().turn).toBe(90);
    expect(heard).toHaveBeenCalledTimes(3);
    stop();
  });

  it("keeps its side from one phone to the next, and goes to one by the person's word", () => {
    askFrame({ hold: "right" });
    layOn(-90);
    expect([sideNow(), frameNow().laid]).toEqual([-90, -90]);
    askFrame(UPRIGHT);
    askFrame({ hold: "right" });
    expect(frameNow().laid).toBe(-90);
    // the sensor is not to have a say
    askFrame({ follow: false });
    lies(0, -90);
    expect([frameNow().turn, frameNow().laid]).toEqual([0, -90]);
  });

  it("knows nothing of how the device is held once nothing lies", () => {
    askFrame({ hold: "right" });
    lies(0, 90);
    expect(frameNow().turn).toBe(-90);
    askFrame({ hold: "upright" });
    askFrame({ hold: "right" });
    expect([frameNow().turn, frameNow().laid]).toEqual([0, -90]);
  });

  it("waits with a finger on the glass, and for a while after it", () => {
    askFrame({ hold: "right" });
    document.dispatchEvent(event("touchstart", 0, { touches: [{}] }));
    lies(0, 90);
    expect(frameNow().turn).toBe(0);
    document.dispatchEvent(event("touchend", 1000, { touches: [] }));
    window.dispatchEvent(event("deviceorientation", 1050, { beta: 0, gamma: 90 }));
    expect(frameNow().turn).toBe(0);
    lies(0, 90, 1100);
    expect(frameNow().turn).toBe(-90);
    document.dispatchEvent(event("touchend", -1e6, { touches: [] }));
  });

  it("knows where a browser's own swipe back begins", () => {
    expect([0, 23, 24, 195, 366, 367, 390].map((clientX) => atSwipeEdge({ clientX }))).toEqual([
      true,
      true,
      false,
      false,
      false,
      true,
      true,
    ]);
  });

  it("asks the sensor nothing while nothing lies", () => {
    const add = vi.spyOn(window, "addEventListener");
    const remove = vi.spyOn(window, "removeEventListener");
    const of = (spy: typeof add | typeof remove) =>
      spy.mock.calls.filter(([type]) => type === "deviceorientation").length;
    askFrame({ upright: true });
    expect(of(add)).toBe(0);
    askFrame({ hold: "right", upright: false });
    expect(of(add)).toBe(1);
    askFrame({ follow: false });
    expect(of(remove)).toBe(1);
    add.mockRestore();
    remove.mockRestore();
  });

  it("gives boxes, points and what lies there in the page's directions while it is turned", () => {
    askFrame({ hold: "right", turned: true });
    const seen: number[][] = [];
    const doc = { elementFromPoint: (x: number, y: number) => (seen.push([x, y]), null) } as unknown as Document;
    const box = () => {
      const b = boxOf({ getBoundingClientRect: () => new DOMRect(10, 700, 20, 44) });
      return [b.left, b.top, b.width, b.height];
    };
    expect(box()).toEqual([700, 360, 44, 20]);
    expect(pointOf({ clientX: 30, clientY: 700 })).toEqual({ x: 700, y: 360 });
    elementAt(700, 360, doc);
    lies(0, 90);
    expect(box()).toEqual([100, 10, 44, 20]);
    expect(pointOf({ clientX: 10, clientY: 744 })).toEqual({ x: 100, y: 10 });
    elementAt(100, 10, doc);
    // the same places on the glass
    expect(seen).toEqual([
      [30, 700],
      [10, 744],
    ]);
  });

  it("follows the window: the system turns it, and the page is turned no more", () => {
    askFrame({ hold: "right" });
    windowOf(844, 390);
    window.dispatchEvent(new Event("resize"));
    expect(frameNow()).toEqual({ turn: 0, laid: 0, foot: "right", width: 844, height: 390 });
  });

  it("says where the device's foot is while the system has the page turned, and no longer", () => {
    const system = (width: number, height: number, angle: number) => {
      windowOf(width, height);
      vi.stubGlobal("screen", { width: 390, height: 844, orientation: { angle } });
      window.dispatchEvent(new Event("resize"));
      return root.dataset.foot;
    };
    expect(root.dataset.foot).toBeUndefined();
    expect([system(844, 390, 90), system(844, 390, 270), system(390, 844, 0)]).toEqual(["right", "left", undefined]);
    // a page that turned itself has its sides by the browser's own words
    askFrame({ hold: "right", turned: true });
    expect([root.dataset.turned, root.dataset.foot]).toEqual(["right", undefined]);
  });

  it("says while the browser's own pinch has the page larger", () => {
    off?.();
    const view = Object.assign(new EventTarget(), { scale: 1 });
    vi.stubGlobal("visualViewport", view);
    off = keepFrame();
    const at = (scale: number) => {
      view.scale = scale;
      view.dispatchEvent(new Event("resize"));
      return [root.dataset.zoomed, pageZoomed()];
    };
    expect([at(1), at(1.8), at(1.001)]).toEqual([
      [undefined, false],
      ["", true],
      [undefined, false],
    ]);
  });

  it("tells a follower each change once, also one that was read before it was told", () => {
    const heard = vi.fn();
    const stop = onFrame(heard);
    window.dispatchEvent(new Event("resize"));
    expect(heard).toHaveBeenCalledTimes(0);
    windowOf(400, 844);
    expect(frameNow().width).toBe(400);
    window.dispatchEvent(new Event("resize"));
    window.dispatchEvent(new Event("resize"));
    expect(heard).toHaveBeenCalledTimes(1);
    stop();
    askFrame({ hold: "right" });
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it("draws a component again when it turns", () => {
    const { container } = render(createElement(() => String(useFrame().turn)));
    expect(container.textContent).toBe("0");
    act(() => {
      askFrame({ hold: "right", turned: true });
    });
    expect(container.textContent).toBe("90");
  });
});

describe("the style sheet", () => {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const rule = (selector: string) => {
    const from = css.indexOf(`\n  ${selector} {`);
    return from < 0 ? "" : css.slice(from, css.indexOf("\n  }", from));
  };

  it("turns the safe areas with the page", () => {
    const right = { top: "right", right: "bottom", bottom: "left", left: "top" };
    const left = { top: "left", right: "top", bottom: "right", left: "bottom" };
    for (const [head, swapped] of Object.entries({ right, left })) {
      for (const [page, glass] of Object.entries(swapped)) {
        expect(rule(":root")).toContain(`--safe-${page}: env(safe-area-inset-${page}, 0px);`);
        expect(rule(`:root[data-turned="${head}"]`)).toContain(`--safe-${page}: env(safe-area-inset-${glass}, 0px);`);
      }
    }
  });

  it("keeps the notch's room free at its own side alone, unless the browser says which side has it", () => {
    for (const [foot, head] of [
      ["right", "left"],
      ["left", "right"],
    ]) {
      const said = rule(`:root[data-foot="${foot}"]`).replaceAll(/\s+/g, " ");
      const [at, far] = [foot, head].map((s) => `env(safe-area-inset-${s}, 0px)`);
      expect(said).toContain(`--safe-${foot}: min( ${at}, max(0.75rem, ${at} - ${far}) );`);
      expect(said).not.toContain(`--safe-${head}`);
    }
  });

  it("lays the turned page out by what the frame sets", () => {
    expect(rule(":root[data-turned]")).toContain("--app-w: var(--turned-w);");
    expect(rule(":root[data-turned]")).toContain("--app-h: var(--turned-h);");
    expect(rule(":root[data-turned] > body")).toContain("transform: var(--turned);");
    expect(rule(":root[data-turned] > body")).toContain("transform-origin: 0 0;");
  });
});
