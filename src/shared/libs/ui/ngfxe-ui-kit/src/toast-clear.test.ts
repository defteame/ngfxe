// SPDX-License-Identifier: MPL-2.0
// The overlays a toast keeps clear of: held while drawn, marked, said to whoever listens as they come and go, grow and
// come to rest, and let go once; a menu by its place and its title, until it starts to close.

import { createElement } from "react";
import { render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  keepMenuClear,
  keepToastClear,
  onToastClear,
  toastClearBoxes,
  toastClearVersion,
  useToastClear,
} from "./toast-clear";

describe("what a toast keeps clear of", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("says when a held element grew or came to rest elsewhere, and not when its box is the same", () => {
    let resized: () => void = () => undefined;
    const ended = vi.fn();
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(f: () => void) {
          resized = f;
        }
        observe() {
          return undefined;
        }
        disconnect() {
          ended();
        }
      },
    );
    const frames: FrameRequestCallback[] = [];
    const frame = () => frames.splice(0).forEach((f) => f(0));
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => frames.push(f));
    const undone = vi.fn();
    vi.stubGlobal("cancelAnimationFrame", undone);
    const el = document.createElement("div");
    const child = el.appendChild(document.createElement("p"));
    let box = new DOMRect(0, 300, 390, 200);
    el.getBoundingClientRect = () => box;
    const release = keepToastClear(el);
    const before = toastClearVersion();
    resized();
    frame();
    expect(toastClearVersion()).toBe(before);
    box = new DOMRect(0, 100, 390, 400);
    // nothing said within the sizes' delivery (what is drawn there may resize the element again: the browser's
    // "ResizeObserver loop" error); once, from the next frame
    resized();
    resized();
    expect(toastClearVersion()).toBe(before);
    frame();
    expect(toastClearVersion()).toBe(before + 1);
    expect(toastClearBoxes()).toEqual([{ left: 0, top: 100, width: 390, height: 400 }]);
    box = new DOMRect(0, 60, 390, 400);
    child.dispatchEvent(new Event("animationend", { bubbles: true }));
    expect(toastClearVersion()).toBe(before + 1);
    el.dispatchEvent(new Event("animationend"));
    expect(toastClearVersion()).toBe(before + 2);
    expect(undone).not.toHaveBeenCalled();
    resized();
    release();
    expect(ended).toHaveBeenCalledOnce();
    expect(undone).toHaveBeenCalledOnce();
  });

  it("holds an element until let go, marks it meanwhile and says each change", () => {
    const el = document.createElement("div");
    let heard = 0;
    const off = onToastClear(() => heard++);
    const before = toastClearVersion();
    const release = keepToastClear(el);
    expect(el.hasAttribute("data-toast-clear")).toBe(true);
    expect(toastClearBoxes()).toHaveLength(1);
    // held twice is held once
    keepToastClear(el);
    expect(toastClearBoxes()).toHaveLength(1);
    release();
    release();
    expect(el.hasAttribute("data-toast-clear")).toBe(false);
    expect(toastClearBoxes()).toEqual([]);
    expect(heard).toBe(2);
    expect(toastClearVersion()).toBe(before + 2);
    off();
  });

  it("holds a menu's place and its title, said once as it is put there, until it starts to close", async () => {
    const title = document.body.appendChild(document.createElement("button"));
    title.id = "a-title";
    title.getBoundingClientRect = () => new DOMRect(1138, 8, 28, 28);
    // the element that puts the menu beside its title, above the window until it has
    const place = document.body.appendChild(document.createElement("div"));
    let box = new DOMRect(0, -1070, 190, 535);
    place.getBoundingClientRect = () => box;
    const menu = place.appendChild(document.createElement("div"));
    menu.setAttribute("aria-labelledby", "a-title");
    menu.setAttribute("data-state", "open");
    const before = toastClearVersion();
    const release = keepMenuClear(menu);
    expect(place.hasAttribute("data-toast-clear")).toBe(true);
    box = new DOMRect(976, 52, 190, 535);
    place.style.transform = "translate(976px, 52px)";
    await Promise.resolve();
    expect(toastClearVersion()).toBe(before + 2);
    expect(toastClearBoxes()).toEqual([
      { left: 976, top: 52, width: 190, height: 535 },
      { left: 1138, top: 8, width: 28, height: 28 },
    ]);
    // its content fades and grows in within its place: nothing more to say
    menu.dispatchEvent(new Event("animationend", { bubbles: true }));
    expect(toastClearVersion()).toBe(before + 2);
    // let go as it starts to close, while it still fades out
    menu.setAttribute("data-state", "closed");
    await Promise.resolve();
    expect(toastClearBoxes()).toEqual([]);
    expect(place.hasAttribute("data-toast-clear")).toBe(false);
    release();
    expect(toastClearVersion()).toBe(before + 3);
    title.remove();
    place.remove();
  });

  it("holds a modal's content while it is drawn", () => {
    function Modal() {
      return createElement("div", { ref: useToastClear<HTMLDivElement>(), role: "dialog" });
    }
    const { unmount, getByRole } = render(createElement(Modal));
    expect(getByRole("dialog").hasAttribute("data-toast-clear")).toBe(true);
    expect(toastClearBoxes()).toHaveLength(1);
    unmount();
    expect(toastClearBoxes()).toEqual([]);
  });
});
