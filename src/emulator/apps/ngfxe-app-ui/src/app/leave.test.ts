// SPDX-License-Identifier: MPL-2.0
// The page's leaving (./leave.ts): its core ended at every `pagehide` — kept in the back-forward cache or not — and
// nothing asked of it then; a page brought back from the cache loaded again.

import { describe, expect, it, vi } from "vitest";

import { installLeave } from "./leave";

/** A window as far as the leaving uses it: its events and its location's reload. */
function fakeWindow() {
  const target = new EventTarget();
  const reload = vi.fn();
  return { win: Object.assign(target, { location: { reload } }) as unknown as Window, reload };
}

const transition = (type: string, persisted: boolean) => Object.assign(new Event(type), { persisted });

describe("the page's leaving", () => {
  it("ends the core at pagehide, kept in the back-forward cache or not, once", () => {
    for (const persisted of [false, true]) {
      const { win, reload } = fakeWindow();
      const end = vi.fn();
      installLeave(win, end);
      win.dispatchEvent(transition("pagehide", persisted));
      expect(end).toHaveBeenCalledTimes(1);
      win.dispatchEvent(transition("pagehide", persisted));
      expect(end).toHaveBeenCalledTimes(1);
      expect(reload).not.toHaveBeenCalled();
    }
  });

  it("loads a page brought back from the back-forward cache again, and no other", () => {
    const { win, reload } = fakeWindow();
    installLeave(win, () => undefined);
    win.dispatchEvent(transition("pageshow", false));
    expect(reload).not.toHaveBeenCalled();
    win.dispatchEvent(transition("pagehide", true));
    win.dispatchEvent(transition("pageshow", true));
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("is removed whole", () => {
    const { win, reload } = fakeWindow();
    const end = vi.fn();
    installLeave(win, end)();
    win.dispatchEvent(transition("pagehide", true));
    win.dispatchEvent(transition("pageshow", true));
    expect(end).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
  });
});
