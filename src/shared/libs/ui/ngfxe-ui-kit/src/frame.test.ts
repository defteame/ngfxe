// SPDX-License-Identifier: MPL-2.0
// The page's frame: when it is turned (by the phone's hold, the window, the pointer, the keyboard, the person's word),
// its size in whole device pixels, boxes and points in the page's directions both ways and back, the browser's own
// numbers where it is not turned, what it leaves on the root, and that a follower hears of each change once.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, cleanup, render } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  askFrame,
  boxOf,
  elementAt,
  frameNow,
  iosHomeScreenApp,
  keepFrame,
  onFrame,
  pageTurn,
  pointOf,
  TURN_BELOW,
  turnedBox,
  turnedPoint,
  UPRIGHT,
  useFrame,
  wholePixels,
  windowHeight,
} from "./frame";
import { QUERIES } from "./layout";

const RIGHT = { ...UPRIGHT, hold: "right" } as const;
const phone = { width: 390, height: 844, finger: true };

describe("the page's turn", () => {
  it("is a quarter to the left for a phone held to the right, on an upright phone's window under a finger", () => {
    expect(pageTurn(phone, RIGHT)).toBe(-90);
    expect(pageTurn(phone, UPRIGHT)).toBe(0);
  });

  it("is none once the system has turned the window", () => {
    expect(pageTurn({ width: 844, height: 390, finger: true }, RIGHT)).toBe(0);
    expect(pageTurn({ width: 390, height: 390, finger: true }, RIGHT)).toBe(0);
  });

  it("is none under a mouse, in a wide window, over the system's keyboard, and where the person wants it upright", () => {
    expect(pageTurn({ ...phone, finger: false }, RIGHT)).toBe(0);
    expect(pageTurn({ width: 768, height: 1024, finger: true }, RIGHT)).toBe(0);
    expect(pageTurn(phone, { ...RIGHT, typing: true })).toBe(0);
    expect(pageTurn(phone, { ...RIGHT, upright: true })).toBe(0);
  });

  it("keeps the page in a phone-shaped window's class, every width either way", () => {
    // the height under which a window under a finger is phone-shaped
    expect(QUERIES.phone).toContain(`(max-height: ${TURN_BELOW - 0.02}px) and (pointer: coarse)`);
    for (let width = 320; width <= 1920; width += 1) {
      const turn = pageTurn({ width, height: 2000, finger: true }, RIGHT);
      expect(turn).toBe(width < TURN_BELOW ? -90 : 0);
    }
  });
});

describe("a turned page's box and points", () => {
  it("has the page's head at the window's left edge and its left end at the window's foot", () => {
    expect(turnedPoint(0, 844, 844)).toEqual({ x: 0, y: 0 });
    expect(turnedPoint(0, 0, 844)).toEqual({ x: 844, y: 0 });
    expect(turnedPoint(390, 844, 844)).toEqual({ x: 0, y: 390 });
    expect(turnedBox({ left: 0, right: 390, top: 0, bottom: 844 }, 844)).toEqual({
      x: 0,
      y: 0,
      width: 844,
      height: 390,
    });
    expect(turnedBox({ left: 10, right: 30, top: 700, bottom: 744 }, 844)).toEqual({
      x: 100,
      y: 10,
      width: 44,
      height: 20,
    });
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
  vi.stubGlobal("matchMedia", (q: string) => ({
    matches: q === "(pointer: coarse)" ? finger : q === "(orientation: landscape)" ? width > height : false,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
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
    askFrame(UPRIGHT);
    off?.();
    off = null;
    vi.unstubAllGlobals();
    root.removeAttribute("style");
    for (const name of ["clientWidth", "clientHeight", "getBoundingClientRect"]) Reflect.deleteProperty(root, name);
  });

  it("is the window's while no phone is held to the right, and leaves nothing but the window's height", () => {
    expect(frameNow()).toEqual({ turn: 0, width: 390, height: 844 });
    expect(root.dataset.turned).toBeUndefined();
    expect(at("--window-h")).toBe("100dvh");
    expect(root.style.length).toBe(1);
  });

  it("gives the browser's own box and point while it is not turned", () => {
    const box = new DOMRect(1.25, 2.5, 3.75, 4);
    expect(boxOf({ getBoundingClientRect: () => box })).toBe(box);
    expect(pointOf({ clientX: 7.5, clientY: 9.25 })).toEqual({ x: 7.5, y: 9.25 });
  });

  it("turns with the phone's hold and back, saying its size and its transform", () => {
    askFrame({ hold: "right" });
    expect(frameNow()).toEqual({ turn: -90, width: 844, height: 390 });
    expect(root.dataset.turned).toBe("");
    expect([at("--turned-w"), at("--turned-h")]).toEqual(["844px", "390px"]);
    expect(at("--turned")).toBe("matrix(0, -1, 1, 0, 0, 844)");
    askFrame({ typing: true });
    expect(frameNow()).toEqual({ turn: 0, width: 390, height: 844 });
    expect(root.dataset.turned).toBeUndefined();
    expect(at("--turned")).toBe("");
  });

  it("gives boxes, points and what lies there in the page's directions while it is turned", () => {
    askFrame({ hold: "right" });
    const b = boxOf({ getBoundingClientRect: () => new DOMRect(10, 700, 20, 44) });
    expect([b.left, b.top, b.width, b.height]).toEqual([100, 10, 44, 20]);
    expect(pointOf({ clientX: 10, clientY: 744 })).toEqual({ x: 100, y: 10 });
    const seen: number[][] = [];
    const doc = { elementFromPoint: (x: number, y: number) => (seen.push([x, y]), null) } as unknown as Document;
    elementAt(100, 10, doc);
    // the same place on the glass
    expect(seen).toEqual([[10, 744]]);
  });

  it("follows the window: the system turns it, and the page is turned no more", () => {
    askFrame({ hold: "right" });
    windowOf(844, 390);
    window.dispatchEvent(new Event("resize"));
    expect(frameNow()).toEqual({ turn: 0, width: 844, height: 390 });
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
      askFrame({ hold: "right" });
    });
    expect(container.textContent).toBe("-90");
  });
});

describe("the style sheet", () => {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const rule = (selector: string) => {
    const from = css.indexOf(`\n  ${selector} {`);
    return from < 0 ? "" : css.slice(from, css.indexOf("\n  }", from));
  };

  it("turns the safe areas with the page", () => {
    const swapped = { top: "left", right: "top", bottom: "right", left: "bottom" };
    for (const [page, glass] of Object.entries(swapped)) {
      expect(rule(":root")).toContain(`--safe-${page}: env(safe-area-inset-${page}, 0px);`);
      expect(rule(":root[data-turned]")).toContain(`--safe-${page}: env(safe-area-inset-${glass}, 0px);`);
    }
  });

  it("lays the turned page out by what the frame sets", () => {
    expect(rule(":root[data-turned]")).toContain("--app-w: var(--turned-w);");
    expect(rule(":root[data-turned]")).toContain("--app-h: var(--turned-h);");
    expect(rule(":root[data-turned] > body")).toContain("transform: var(--turned);");
    expect(rule(":root[data-turned] > body")).toContain("transform-origin: 0 0;");
  });
});
