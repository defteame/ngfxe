// SPDX-License-Identifier: MPL-2.0
// A box that scrolls only when it must (`./snug-scroll.ts`): its end padding gives way to an overflow within it;
// beyond the padding it scrolls by more than the padding. Its sizes are watched without tripping the browser's loop
// check. It is marked while, and only while, it scrolls. A box as tall as its content takes a hit band hanging past its
// end into its padding.

import { cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { snugPadding, useSnugScroll } from "./snug-scroll";

describe("a snug scroll", () => {
  it("keeps its padding where the content fits", () => {
    expect(snugPadding(0, 16)).toBe(16);
    expect(snugPadding(-40, 16)).toBe(16);
  });

  it("gives its padding way to an overflow within it: the content fits whole", () => {
    for (const over of [1, 2, 8, 15, 16]) {
      const pad = snugPadding(over, 16);
      expect(pad).toBe(16 - over);
      // with that padding the box's overflow is none
      expect(over - (16 - pad)).toBe(0);
    }
  });

  it("keeps its padding past it: a real scroll, by more than the padding", () => {
    for (const over of [17, 40, 300]) expect(snugPadding(over, 16)).toBe(16);
  });
});

/** A size observer as the hook uses it: what it watches (with the options given), told by `deliver`. */
class Observer {
  static made: Observer[] = [];
  /** The one the hook made. */
  static only(): Observer {
    const [o] = Observer.made;
    if (o === undefined || Observer.made.length !== 1) throw new Error("not one size observer");
    return o;
  }
  readonly watched = new Map<Element, ResizeObserverOptions | undefined>();
  private readonly tell: ResizeObserverCallback;
  constructor(tell: ResizeObserverCallback) {
    this.tell = tell;
    Observer.made.push(this);
  }
  observe(el: Element, options?: ResizeObserverOptions): void {
    this.watched.set(el, options);
  }
  unobserve(el: Element): void {
    this.watched.delete(el);
  }
  disconnect(): void {
    this.watched.clear();
  }
  deliver(): void {
    this.tell([], this);
  }
}

describe("a snug scroll's watching", () => {
  // the box's content, its room and its classes' end padding, px; its scroll height its content and its padding
  let content = 0;
  const ROOM = 400;
  const PAD = 16;
  const frames = new Map<number, FrameRequestCallback>();
  let frameId = 0;
  let box: HTMLDivElement;

  beforeEach(() => {
    Observer.made = [];
    frames.clear();
    vi.stubGlobal("ResizeObserver", Observer);
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => {
      frames.set(++frameId, f);
      return frameId;
    });
    vi.stubGlobal("cancelAnimationFrame", (n: number) => frames.delete(n));
    vi.stubGlobal("getComputedStyle", (e: HTMLElement) => ({
      paddingBottom: e.style.paddingBottom === "" ? `${String(PAD)}px` : e.style.paddingBottom,
    }));
    box = document.createElement("div");
    box.append(document.createElement("p"), document.createElement("p"));
    document.body.append(box);
    Object.defineProperty(box, "clientHeight", { configurable: true, get: () => ROOM });
    Object.defineProperty(box, "scrollHeight", {
      configurable: true,
      get: () => Math.max(ROOM, content + (parseFloat(getComputedStyle(box).paddingBottom) || 0)),
    });
  });

  afterEach(() => {
    cleanup();
    box.remove();
    vi.unstubAllGlobals();
  });

  const nextFrame = () => {
    const due = [...frames.values()];
    frames.clear();
    for (const f of due) f(0);
  };

  it("watches the box by its border box, its children by their content", () => {
    content = 300;
    renderHook(() => {
      useSnugScroll(box);
    });
    const sizes = Observer.only();
    expect(sizes.watched.get(box)).toEqual({ box: "border-box" });
    for (const c of box.children) {
      expect(sizes.watched.has(c)).toBe(true);
      expect(sizes.watched.get(c)).toBeUndefined();
    }
  });

  it("is snug before the frame it opens in: a pixel's overflow taken off its padding at once", () => {
    content = ROOM - PAD + 3;
    renderHook(() => {
      useSnugScroll(box);
    });
    expect(box.style.paddingBottom).toBe(`${String(PAD - 3)}px`);
    expect(box.scrollHeight - box.clientHeight).toBe(0);
  });

  it("watches afresh from the next frame where a change made as sizes are told moved them, else goes on", () => {
    content = 300;
    renderHook(() => {
      useSnugScroll(box);
    });
    const sizes = Observer.only();
    // nothing to change: still watched, nothing put off
    sizes.deliver();
    expect(sizes.watched.size).toBe(3);
    expect(frames.size).toBe(0);
    // the content grows to overflow by 5 px: the padding gives way within the delivery, the watching stops in it
    content = ROOM - PAD + 5;
    sizes.deliver();
    expect(box.style.paddingBottom).toBe(`${String(PAD - 5)}px`);
    expect(sizes.watched.size).toBe(0);
    expect(frames.size).toBe(1);
    // the next frame: watched again as at first, the box by its border box
    nextFrame();
    expect(sizes.watched.get(box)).toEqual({ box: "border-box" });
    expect(sizes.watched.size).toBe(3);
    // the content shrinks: its padding, by which a dialog's body grows, is given back from the next frame, never
    // within the delivery, where whoever watches the dialog has been told its size already
    content = 200;
    sizes.deliver();
    expect(box.style.paddingBottom).toBe(`${String(PAD - 5)}px`);
    expect(sizes.watched.size).toBe(0);
    expect(frames.size).toBe(1);
    nextFrame();
    expect(box.style.paddingBottom).toBe("");
    expect(sizes.watched.size).toBe(3);
    // told again as it is watched afresh: nothing left to change, nothing put off
    sizes.deliver();
    expect(frames.size).toBe(0);
  });

  it("follows the window's height, and gives its padding back when let go", () => {
    content = 300;
    const { unmount } = renderHook(() => {
      useSnugScroll(box);
    });
    content = ROOM - PAD + 2;
    window.dispatchEvent(new Event("resize"));
    expect(box.style.paddingBottom).toBe(`${String(PAD - 2)}px`);
    unmount();
    expect(box.style.paddingBottom).toBe("");
    expect(Observer.only().watched.size).toBe(0);
    window.dispatchEvent(new Event("resize"));
    expect(box.style.paddingBottom).toBe("");
  });

  it("is marked while it scrolls: not where it fits or a pixel's overflow is taken off its padding", () => {
    content = 300;
    const { unmount } = renderHook(() => {
      useSnugScroll(box);
    });
    expect(box.hasAttribute("data-overflow")).toBe(false);
    content = ROOM - PAD + 4;
    window.dispatchEvent(new Event("resize"));
    expect(box.hasAttribute("data-overflow")).toBe(false);
    content = ROOM + 40;
    window.dispatchEvent(new Event("resize"));
    expect(box.hasAttribute("data-overflow")).toBe(true);
    // a change of the mark alone is a change: watched afresh from the next frame (the head's and foot's lines)
    content = 100;
    const sizes = Observer.only();
    sizes.deliver();
    expect(box.hasAttribute("data-overflow")).toBe(false);
    expect(frames.size).toBe(1);
    content = ROOM + 40;
    window.dispatchEvent(new Event("resize"));
    unmount();
    expect(box.hasAttribute("data-overflow")).toBe(false);
  });

  it("takes a hit band hanging past its end into its padding where it is as tall as its content", () => {
    // the box as tall as its content and its padding; a control's band hanging `BAND` px past the content's end
    const BAND = PAD + 1;
    content = 120;
    const pad = () => parseFloat(getComputedStyle(box).paddingBottom) || 0;
    Object.defineProperty(box, "clientHeight", { get: () => content + pad() });
    Object.defineProperty(box, "scrollHeight", { get: () => Math.max(content + pad(), content + BAND) });
    renderHook(() => {
      useSnugScroll(box);
    });
    expect(box.style.paddingBottom).toBe(`${String(BAND)}px`);
    expect(box.scrollHeight - box.clientHeight).toBe(0);
    expect(box.hasAttribute("data-overflow")).toBe(false);
  });

  it("keeps the height of a box whose room is no whole number of pixels: the part taken too much goes back", () => {
    // the box as tall as its content and its padding up to a cap; its sizes are told in whole pixels
    const CAP = 400.25;
    content = CAP - PAD + 2.75;
    const pad = () => parseFloat(box.style.paddingBottom === "" ? String(PAD) : box.style.paddingBottom);
    const height = () => Math.min(CAP, content + pad());
    vi.stubGlobal("getComputedStyle", () => ({ paddingBottom: `${String(pad())}px`, height: `${String(height())}px` }));
    Object.defineProperty(box, "clientHeight", { get: () => Math.round(height()) });
    Object.defineProperty(box, "scrollHeight", { get: () => Math.round(Math.max(height(), content + pad())) });
    renderHook(() => {
      useSnugScroll(box);
    });
    expect(box.scrollHeight - box.clientHeight).toBe(0);
    expect(height()).toBe(CAP);
    expect(pad()).toBe(PAD - 2.75);
  });

  it("scrolls where neither giving way nor growing ends an overflow", () => {
    // the box's room fixed, a band hanging past what it shows that no padding takes in
    content = ROOM - PAD;
    Object.defineProperty(box, "scrollHeight", { get: () => ROOM + 4 });
    renderHook(() => {
      useSnugScroll(box);
    });
    expect(box.style.paddingBottom).toBe("");
    expect(box.hasAttribute("data-overflow")).toBe(true);
  });
});
