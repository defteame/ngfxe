// SPDX-License-Identifier: MPL-2.0
// The env adapter: each answer its query's (iOS's home-screen app by its own word), a page without media a desktop's
// browser tab's, the display mode's changes told.

import { describe, expect, it, vi } from "vitest";

import {
  displayMode,
  ENV_QUERIES,
  fingerOnly,
  onDisplayMode,
  reducedMotion,
  softKeyboard,
  touchScreen,
  type MediaHost,
} from "./env";

/** A window whose media answer yes to `yes` alone, with what each query's list was asked to tell. */
function host(yes: string[], nav: object = {}) {
  const told = new Map<string, () => void>();
  const h: MediaHost = {
    navigator: nav as Navigator,
    matchMedia: (q: string) =>
      ({
        matches: yes.includes(q),
        addEventListener: (_: string, f: () => void) => told.set(q, f),
        removeEventListener: () => told.delete(q),
      }) as unknown as MediaQueryList,
  };
  return { h, told };
}

describe("the env adapter", () => {
  it("says how the page is shown", () => {
    expect(displayMode(host([]).h)).toBe("browser");
    expect(displayMode(host([ENV_QUERIES.standalone]).h)).toBe("standalone");
    expect(displayMode(host([ENV_QUERIES.fullscreen, ENV_QUERIES.standalone]).h)).toBe("fullscreen");
    expect(displayMode(host([], { standalone: true }).h)).toBe("standalone");
  });

  it("tells the display mode's changes until it is let go", () => {
    const { h, told } = host([]);
    const f = vi.fn();
    const off = onDisplayMode(f, h);
    told.get(ENV_QUERIES.standalone)?.();
    expect(f).toHaveBeenCalledTimes(1);
    off();
    expect(told.size).toBe(0);
  });

  it("says what the device can do", () => {
    const { h } = host([ENV_QUERIES.reducedMotion, ENV_QUERIES.touchScreen, ENV_QUERIES.fingerOnly]);
    expect([reducedMotion(h), touchScreen(h), fingerOnly(h), softKeyboard(h)]).toEqual([true, true, true, true]);
    const desk = host([ENV_QUERIES.fine]).h;
    expect([reducedMotion(desk), touchScreen(desk), fingerOnly(desk), softKeyboard(desk)]).toEqual([
      false,
      false,
      false,
      false,
    ]);
  });

  it("counts no finger alone where a fine pointer is there too (a tablet with a trackpad)", () => {
    const tablet = host([ENV_QUERIES.touchScreen, ENV_QUERIES.fingerOnly, ENV_QUERIES.fine]).h;
    expect([touchScreen(tablet), fingerOnly(tablet), softKeyboard(tablet)]).toEqual([true, false, false]);
  });

  it("answers as a desktop's browser tab where the page has no media", () => {
    const none = {} as MediaHost;
    expect([displayMode(none), reducedMotion(none), touchScreen(none), softKeyboard(none)]).toEqual([
      "browser",
      false,
      false,
      false,
    ]);
  });
});
