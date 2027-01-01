// SPDX-License-Identifier: MPL-2.0
// Home's status line: one line, its words cut at its end where the bar is narrow, and whole in its tooltip (on a
// phone's window whole in the bar, which grows with them); the bar stands only while it has something to say, at every
// window, its words a live region all the while; on a phone turned on its side the page leads with its content.

import { act, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { STATUS_ROOM } from "../../shared/layout/barHeights";
import { renderIn, started, wordsAre } from "../../test/harness";
import { HomeStatusLine } from "./HomeStatusLine";

/** A phone turned on its side: a finger alone, a window too short for a tablet's (happy-dom's window: its media
 *  queries follow it; its own answer to a list with a comma in it is none). */
function turned(): void {
  const real = window.matchMedia.bind(window);
  const answers: Record<string, boolean> = {
    "(hover: hover)": false,
    "(max-width: 639.98px), (max-height: 499.98px) and (pointer: coarse)": true,
  };
  vi.spyOn(window, "matchMedia").mockImplementation((q: string) => {
    const list = real(q);
    const answer = answers[q];
    Object.defineProperty(list, "matches", { get: () => answer ?? real(q).matches });
    return list;
  });
  viewport(844, 390);
}

function viewport(width: number, height: number): void {
  (
    window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
  ).happyDOM.setViewport({ width, height });
}

afterEach(() => {
  vi.restoreAllMocks();
  viewport(1024, 768);
});

describe("Home's status line", () => {
  it("says the core's news, whole in its tooltip where the bar cuts it", async () => {
    const h = await started();
    renderIn(h, <HomeStatusLine />);
    const words = "The flash image AB-12 V 01.00 could not be read: the file is not a flash image of this phone.";
    act(() => {
      h.store.setState({ message: { text: words, error: true } });
    });
    expect(screen.getByText(wordsAre(words))).toHaveAttribute("title", words);
    expect(screen.getByRole("status")).toHaveClass("truncate");
  });

  it("says them whole on a phone's window, on as many lines as they take", async () => {
    turned();
    const h = await started();
    renderIn(h, <HomeStatusLine />);
    const words = "Took 1 file no phone can run off the list: Poly3D.jar. The file itself is untouched.";
    act(() => {
      h.store.setState({ message: { text: words, error: false } });
    });
    expect(document.querySelector("[data-status-bar]")).toHaveClass("h-auto");
    expect(screen.getByRole("status")).not.toHaveClass("truncate");
    expect(screen.getByText(wordsAre(words))).toHaveClass("wrap-anywhere");
  });

  it("stands only while it has something to say, its words a live region all the while", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    act(() => {
      h.store.setState({ message: null, scanning: false });
    });
    const bar = document.querySelector("[data-status-bar]");
    // out of sight and taking no room, its live region still there for the words to come
    expect(bar).toHaveAttribute("data-status-bar-away");
    expect(bar).toHaveClass("sr-only");
    expect(bar?.querySelector('[role="status"][aria-live="polite"]')).not.toBeNull();
    // the page keeps the bar's room under its last row, there or not
    const column = document.querySelector("main > div")?.className;
    expect(column).toContain(STATUS_ROOM.end.split(" ")[0]);
    act(() => {
      h.store.setState({ message: { text: "Everyday phone is deleted", error: false } });
    });
    expect(bar).not.toHaveAttribute("data-status-bar-away");
    expect(within(bar as HTMLElement).getByRole("status")).toHaveTextContent("Everyday phone is deleted");
    // over the page's foot, in that room: out of the page's flow, so the page is as it was
    expect(bar).toHaveClass("absolute", "bottom-0");
    expect(document.querySelector("main > div")?.className).toBe(column);
    // Loading… too
    act(() => {
      h.store.setState({ message: null, scanning: true });
    });
    expect(bar).not.toHaveAttribute("data-status-bar-away");
    expect(bar).toHaveTextContent("Loading…");
    act(() => {
      h.store.setState({ scanning: false });
    });
    expect(bar).toHaveAttribute("data-status-bar-away");
  });

  it("stands while a development build's diagnostics mark is in it", async () => {
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    act(() => {
      h.store.setState({ message: null, scanning: false });
    });
    const bar = document.querySelector("[data-status-bar]");
    expect(bar).toHaveAttribute("data-status-bar-away");
    const mark = document.createElement("span");
    mark.textContent = "Diagnostics on";
    await act(async () => {
      bar?.querySelector("[data-diag-slot]")?.append(mark);
      await Promise.resolve();
    });
    expect(bar).not.toHaveAttribute("data-status-bar-away");
  });

  it("on a phone turned on its side, the page's column tighter", async () => {
    turned();
    const h = await started();
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    act(() => {
      h.store.setState({ message: null, scanning: false });
    });
    expect(document.querySelector("[data-status-bar]")).toHaveAttribute("data-status-bar-away");
    // the page's sections closer, its column's padding a step less
    const column = document.querySelector("main > div");
    expect(column).toHaveClass("gap-4", "pt-3");
    expect(column).not.toHaveClass("gap-page-gap");
  });
});
