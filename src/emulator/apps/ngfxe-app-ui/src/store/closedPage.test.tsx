// SPDX-License-Identifier: MPL-2.0
// The note of the running phone (./closedPage.ts) over a tab's storage and history entry, and Home's line for a page
// the browser closed: said once, with the phone's Start, and not after a stop, a reload, in another tab's turn or for
// a phone that is gone.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { App } from "../app/App";
import { renderIn, runningStore, started, type Harness } from "../test/harness";
import { CLOSED_LOCK_MS, LEFT_KEY, RUNNING_KEY, sayClosed, takeNote, thisPage, watchRunning } from "./closedPage";

const WORDS = /^The browser closed this page while .+ was running\.$/;

/** The page told that it is left, as a browser tells it. */
function leave(persisted: boolean): void {
  const e = new Event("pagehide");
  Object.defineProperty(e, "persisted", { value: persisted });
  window.dispatchEvent(e);
}

/** How this page was loaded, as the browser says it. */
function loadedBy(type: string): void {
  vi.spyOn(performance, "getEntriesByType").mockReturnValue([{ type } as unknown as PerformanceEntry]);
}

/** The note of a page the browser closed while the phone `key` ran. */
const closed = (key: string) => ({ key, id: "closed", anew: true });

/** A page with a phone running, noted; its key. */
async function noted(): Promise<{ h: Harness; key: string }> {
  const h = await started();
  watchRunning(h.store);
  // one that every core here lists
  await h.store.getState().startPhone(h.store.getState().library?.phones[0]?.key ?? "");
  const key = h.store.getState().phone?.key;
  if (key === undefined) throw new Error("no phone runs");
  return { h, key };
}

beforeEach(() => {
  window.sessionStorage.clear();
  window.localStorage.removeItem(LEFT_KEY);
  window.history.replaceState({ other: 1 }, "", "/");
});
afterEach(() => {
  // the watch of a page no test left
  leave(false);
  vi.restoreAllMocks();
});

/** What the next load of the tab finds and, on a Home that lists the phone, whether it says so. */
async function nextLoad(type: string): Promise<{ key: string | undefined; said: boolean }> {
  loadedBy(type);
  const note = takeNote();
  if (note === null) return { key: undefined, said: false };
  const h = await started();
  await sayClosed(h.store, note);
  return { key: note.key, said: h.store.getState().closedPhone === note.key };
}

describe("the note of the running phone", () => {
  it("is found by the next load of a page that was told nothing, once, and leaves the entry's own state", async () => {
    const { key } = await noted();
    expect(await nextLoad("navigate")).toEqual({ key, said: true });
    expect(takeNote()).toBeNull();
    expect(window.history.state).toEqual({ other: 1 });
  });

  it("is found in a tab opened again from its session, whose storage is empty", async () => {
    const { key } = await noted();
    window.sessionStorage.clear();
    expect(await nextLoad("back_forward")).toEqual({ key, said: true });
  });

  it("goes when the phone stops", async () => {
    const { h } = await noted();
    act(() => {
      h.store.getState().stop(true);
    });
    await waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    expect(window.sessionStorage.getItem(RUNNING_KEY)).toBeNull();
    expect(takeNote()).toBeNull();
  });

  it("is of a page that was left, by that page's word: a reload, another address and Back", async () => {
    const { key } = await noted();
    leave(false);
    expect(await nextLoad("reload")).toEqual({ key, said: false });
    // the word of one page is not another's
    await noted();
    expect((await nextLoad("reload")).said).toBe(true);
  });

  it("is of a page left for the back-forward cache: said at Back, not at its address opened anew", async () => {
    await noted();
    leave(true);
    // back, and loaded again: that second leaving says nothing
    leave(false);
    expect((await nextLoad("reload")).said).toBe(true);
    await noted();
    leave(true);
    expect((await nextLoad("navigate")).said).toBe(false);
  });

  it("is of a page that was left, though its word comes after the next load has read the note", async () => {
    await noted();
    loadedBy("navigate");
    const note = takeNote();
    if (note === null) throw new Error("no note");
    const h = await started();
    const said = sayClosed(h.store, note);
    leave(true);
    await said;
    expect(h.store.getState().closedPhone).toBeNull();
  });

  it("is kept in the entry's state alone where the browser refuses the tab's storage", async () => {
    vi.spyOn(window, "sessionStorage", "get").mockImplementation(() => {
      throw new DOMException("no", "SecurityError");
    });
    const { key } = await noted();
    loadedBy("navigate");
    expect(takeNote(thisPage())?.key).toBe(key);
  });
});

describe("Home's line for a page the browser closed", () => {
  /** Home after such a close, the phone that ran being `key` (none: the first listed). */
  async function home(key?: string): Promise<Harness> {
    const h = await started();
    renderIn(h, <App />);
    await act(() => sayClosed(h.store, closed(key ?? h.store.getState().library?.phones[0]?.key ?? "")));
    return h;
  }

  it("names the phone and starts it; a phone started takes the line away", async () => {
    const h = await home();
    const phone = h.store.getState().library?.phones[0];
    watchRunning(h.store);
    expect(screen.getByText(WORDS)).toHaveTextContent(phone?.name ?? "?");
    const line = screen.getByText(WORDS).closest<HTMLElement>("[data-closed-page]");
    const start = [...(line?.querySelectorAll("button") ?? [])][0];
    expect(start).toHaveTextContent(`Start ${phone?.name ?? "?"}`);
    await userEvent.click(start as HTMLElement);
    await waitFor(() => {
      expect(h.store.getState().phone?.key).toBe(phone?.key);
    });
    expect(h.store.getState().closedPhone).toBeNull();
    expect(screen.queryByText(WORDS)).toBeNull();
  });

  it("says that the phone is starting, once however often it is pressed, and waits for another's start", async () => {
    const h = await home();
    const [first, other] = (h.store.getState().library?.phones ?? []).filter((p) => p.why === null);
    if (first === undefined || other === undefined) throw new Error("the demo core lists two phones that start");
    const line = screen.getByText(WORDS).closest<HTMLElement>("[data-closed-page]");
    if (line === null) throw new Error("no line");
    const open = vi.spyOn(h.core, "open");
    // the phone before still being closed: a start waits for that
    h.store.setState({ closing: true });
    const start = within(line).getByRole("button", { name: `Start ${first.name}` });
    await userEvent.click(start);
    expect(start).toHaveTextContent("Starting…");
    expect(start).toHaveAttribute("aria-busy", "true");
    // the list's row of that phone says the same
    expect(screen.getAllByRole("button", { name: `Starting ${first.name}…` })).toHaveLength(2);
    await userEvent.click(start);
    expect(h.store.getState().message).toBeNull();
    act(() => {
      h.store.setState({ starting: { key: other.key } });
    });
    expect(start).toBeDisabled();
    expect(start).toHaveTextContent(`Start ${first.name}`);
    act(() => {
      h.store.setState({ starting: { key: first.key }, closing: false });
    });
    await waitFor(() => {
      expect(h.store.getState().phone?.key).toBe(first.key);
    });
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("goes at its ×", async () => {
    await home();
    const line = screen.getByText(WORDS).closest<HTMLElement>("[data-closed-page]");
    if (line === null) throw new Error("no line");
    await userEvent.click(within(line).getByRole("button", { name: "Close" }));
    expect(screen.queryByText(WORDS)).toBeNull();
  });

  it("is not said for a phone that is gone", async () => {
    await home("phone:gone");
    expect(screen.queryByText(WORDS)).toBeNull();
  });

  it("is not said while another tab runs the phone, nor where a phone runs here", async () => {
    const h = await started();
    const key = h.store.getState().library?.phones[0]?.key ?? "";
    const before = navigator.locks as LockManager | undefined;
    const query = () => Promise.resolve({ held: [{ name: `ngfxe-phone:phones/${key.slice("phone:".length)}` }] });
    Object.defineProperty(navigator, "locks", { configurable: true, value: { query } });
    vi.useFakeTimers();
    onTestFinished(() => {
      vi.useRealTimers();
      Object.defineProperty(navigator, "locks", { configurable: true, value: before });
    });
    const said = sayClosed(h.store, closed(key));
    await vi.advanceTimersByTimeAsync(CLOSED_LOCK_MS + 1000);
    await said;
    expect(h.store.getState().closedPhone).toBeNull();
    vi.useRealTimers();
    const r = await runningStore();
    await sayClosed(r.store, closed(r.store.getState().phone?.key ?? ""));
    expect(r.store.getState().closedPhone).toBeNull();
  });
});
