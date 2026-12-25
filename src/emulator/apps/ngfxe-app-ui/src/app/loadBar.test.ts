// SPDX-License-Identifier: MPL-2.0
// The browser's loading bar ended by the page (./loadBar.ts): the address, the kept state and the tab's history stay.

import { afterEach, describe, expect, it, vi } from "vitest";

import { endStuckLoad } from "./loadBar";

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the browser's loading bar", () => {
  it("is ended by a navigation within the document that leaves the address, the state and the history as they are", () => {
    window.history.pushState({ kept: 1 }, "", "/?try=6220&core=demo#part");
    const before = { href: window.location.href, length: window.history.length };
    const replaced = vi.spyOn(window.history, "replaceState");
    endStuckLoad(window);
    expect(replaced).toHaveBeenCalledOnce();
    expect({ href: window.location.href, length: window.history.length }).toEqual(before);
    expect(window.history.state).toEqual({ kept: 1 });
  });

  it("a page that may not touch its history starts all the same", () => {
    vi.spyOn(window.history, "replaceState").mockImplementation(() => {
      throw new DOMException("no", "SecurityError");
    });
    expect(() => {
      endStuckLoad(window);
    }).not.toThrow();
  });
});
