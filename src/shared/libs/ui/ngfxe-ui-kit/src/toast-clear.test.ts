// SPDX-License-Identifier: MPL-2.0
// The modals a toast keeps clear of: held while drawn, marked, said to whoever listens as they come and go, grow and come
// to rest, and let go once.

import { createElement } from "react";
import { render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { keepToastClear, onToastClear, toastClearBoxes, toastClearVersion, useToastClear } from "./toast-clear";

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
    const el = document.createElement("div");
    const child = el.appendChild(document.createElement("p"));
    let box = new DOMRect(0, 300, 390, 200);
    el.getBoundingClientRect = () => box;
    const release = keepToastClear(el);
    const before = toastClearVersion();
    resized();
    expect(toastClearVersion()).toBe(before);
    box = new DOMRect(0, 100, 390, 400);
    resized();
    expect(toastClearVersion()).toBe(before + 1);
    expect(toastClearBoxes()).toEqual([{ left: 0, top: 100, width: 390, height: 400 }]);
    box = new DOMRect(0, 60, 390, 400);
    child.dispatchEvent(new Event("animationend", { bubbles: true }));
    expect(toastClearVersion()).toBe(before + 1);
    el.dispatchEvent(new Event("animationend"));
    expect(toastClearVersion()).toBe(before + 2);
    release();
    expect(ended).toHaveBeenCalledOnce();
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
