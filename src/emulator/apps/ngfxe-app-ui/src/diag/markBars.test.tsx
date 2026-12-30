// SPDX-License-Identifier: MPL-2.0
// The collector's mark (`./mark.ts`) on the app's pages: in each bottom bar's flow, at the window's corner where no bar
// is drawn, following the bars as the page changes, in the page's own colour tokens.

import { act, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../app/App";
import { StartFailure } from "../app/StartFailure";
import { BAR, BAR_FIT } from "../shared/layout/shell";
import { renderIn, running, started } from "../test/harness";
import { showMark } from "./mark";
import { runningPhone } from "../test/app";

const mark = () => document.getElementById("ngfxe-diag-mark");

/** The window `width` × `height` (happy-dom's: its media queries follow it), a finger's where `finger`. */
function windowOf(width: number, height: number, finger = false): void {
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({ width, height });
  Object.defineProperty(window, "innerWidth", { configurable: true, value: width });
  if (!finger) return;
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
    const list = real(q);
    const answer = /pointer:\s*coarse/.test(q) ? true : /hover:\s*hover|pointer:\s*fine/.test(q) ? false : null;
    if (answer !== null) Object.defineProperty(list, "matches", { get: () => answer });
    return list;
  });
}

let off: (() => void) | null = null;

beforeEach(() => {
  mark()?.remove();
});

afterEach(() => {
  off?.();
  off = null;
  vi.restoreAllMocks();
  windowOf(1024, 768);
});

/** The demo phone started and running in the app. */
const phone = () => runningPhone("dies/ab12-0100/r3/final.nor");

describe("the diagnostics mark on the app's pages", () => {
  it("stands at the end of Home's status bar, in its flow", async () => {
    const h = await started();
    renderIn(h, <App />);
    const bar = await waitFor(() => {
      const b = document.querySelector<HTMLElement>("footer[data-status-bar]");
      if (!b) throw new Error("no status bar yet");
      return b;
    });
    off = showMark(document);
    expect(mark()?.closest("footer[data-status-bar]")).toBe(bar);
    expect(mark()?.style.position).toBe("relative");
    // the bar's last item: after its words
    expect(bar.lastElementChild?.contains(mark())).toBe(true);
    // the bar's ghost button in the bar's quiet words: no fill of its own, nothing dimmed, no inline colour
    expect(mark()?.className).toContain("text-muted-foreground");
    expect(mark()?.style.color).toBe("");
    expect(mark()?.style.backgroundColor).toBe("");
    expect(mark()?.style.opacity).toBe("");
    // the kit's states: the quiet fills under the pointer and while held, the focus ring inside it, a small item's band
    // (a finger's 44 px, nothing past it under a mouse) reaching up from its foot, never past the window's
    const look = mark()?.className.split(/\s+/) ?? [];
    expect(look).toEqual(
      expect.arrayContaining([
        "not-disabled:hover:overlay-hover",
        "pressed:overlay-pressed",
        "after:absolute",
        "after:inset-x-0",
        "after:bottom-0",
        "after:top-auto",
      ]),
    );
    expect(look.some((c) => c.startsWith("after:h-[max(100%,min(var(--spacing-target),"))).toBe(true);
    expect(look).not.toContain("after:top-1/2");
    expect(look).toContain("focus-visible:outline-offset-(--focus-offset-inset)");
  });

  it("stands in the running phone's status bar, before what joins its end", async () => {
    windowOf(1440, 900);
    await phone();
    off = showMark(document);
    const bar = mark()?.closest<HTMLElement>("footer[data-status-bar]");
    expect(bar).not.toBeNull();
    expect(bar?.querySelector("[data-hint]")).not.toBeNull();
    expect(mark()?.style.position).toBe("relative");
  });

  it("gives way to the bar's own words: they go after its own, down to its sign, never cut short", async () => {
    windowOf(1440, 900);
    await phone();
    off = showMark(document);
    const m = mark();
    if (!m) throw new Error("no mark");
    const slot = m.closest<HTMLElement>("[data-diag-slot]");
    if (!slot) throw new Error("the mark in no bar's place");
    // its sign and its words, whole: where they have no room the bar's place asks for the sign alone, and the words are
    // its title
    expect(slot).toHaveAttribute("data-diag-slot", "");
    expect(m.querySelector("svg")).not.toBeNull();
    expect(m).toHaveTextContent(/^Diagnostics on$/);
    expect(m.className).not.toContain("truncate");
    expect(m.title).toBe("Diagnostics on");
    expect(BAR_FIT.indexOf("mark")).toBeLessThan(BAR_FIT.indexOf("cell"));
    // what it gives way to: the hint's floor, an element of its own (`[data-hint-floor]`) in the hint of the bar that
    // holds the mark's place
    const bar = m.closest<HTMLElement>("footer[data-status-bar]");
    const hint = bar?.querySelector<HTMLElement>("[data-hint]");
    if (!bar || !hint) throw new Error("no running phone's bar, or no hint in it");
    expect(m.parentElement).toBe(slot);
    expect(slot.parentElement).toBe(bar);
    expect(hint.parentElement).toBe(bar);
    expect(hint.querySelector("[data-hint-floor]")).not.toBeNull();
    act(() => {
      windowOf(BAR.mark - 1, 900);
      window.dispatchEvent(new Event("resize"));
    });
    await waitFor(() => {
      expect(mark()?.closest("[data-diag-slot]")).toHaveAttribute("data-diag-slot", "sign");
    });
  });

  it("stands in the phone's bar on a phone's window, outside the toasts' band, before its controls", async () => {
    windowOf(390, 844, true);
    await phone();
    expect(document.querySelector("[data-shell]")).toHaveAttribute("data-shell", "phone");
    off = showMark(document);
    const line = mark()?.closest<HTMLElement>("[data-status-line]");
    expect(line).not.toBeNull();
    expect(mark()?.closest("[data-toast-band]")).toBeNull();
    // the sign alone, an item like the others
    expect(mark()?.closest("[data-diag-slot]")).toHaveAttribute("data-diag-slot", "sign");
    expect(mark()?.style.position).toBe("relative");
  });

  it("goes from Home's bar to the phone's as the phone is started", async () => {
    const h = await started();
    renderIn(h, <App />);
    await waitFor(() => {
      if (!document.querySelector("footer[data-status-bar] [data-diag-slot]")) throw new Error("no place yet");
    });
    off = showMark(document);
    expect(mark()?.closest("footer")?.querySelector("[data-hint]")).toBeNull();
    await act(async () => {
      await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    });
    await act(async () => {
      await running(h);
    });
    await waitFor(() => {
      expect(mark()?.closest("footer[data-status-bar]")?.querySelector("[data-hint]")).not.toBeNull();
    });
  });

  it("keeps the window's corner where no bar is drawn: the start's failure", () => {
    render(<StartFailure message="no WebAssembly here" />);
    off = showMark(document);
    expect(mark()?.parentElement).toBe(document.body);
    expect(mark()?.style.position).toBe("fixed");
    // over the page, a chip of the popover's tokens with the kit's hover and press, nothing dimmed; the note it opens
    // in the popover's tokens too
    expect(mark()?.className.split(/\s+/)).toEqual(
      expect.arrayContaining(["bg-popover", "text-popover-foreground", "pressed:overlay-pressed"]),
    );
    expect(mark()?.style.opacity).toBe("");
    const note = document.getElementById("ngfxe-diag-note");
    expect(note?.style.backgroundColor).toBe("var(--popover)");
    expect(note?.style.color).toBe("var(--popover-foreground)");
  });
});
