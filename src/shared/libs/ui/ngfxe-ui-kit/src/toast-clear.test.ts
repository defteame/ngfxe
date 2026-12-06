// SPDX-License-Identifier: MPL-2.0
// The modals a toast keeps clear of: held while drawn, marked, said to whoever listens as they come and go, and let go
// once.

import { createElement } from "react";
import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { keepToastClear, onToastClear, toastClearBoxes, toastClearVersion, useToastClear } from "./toast-clear";

describe("what a toast keeps clear of", () => {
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
