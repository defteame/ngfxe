// SPDX-License-Identifier: MPL-2.0
// The note of the running phone (./closedPage.ts) over a tab's storage and history entry, the phone started again after
// its browser closed the page, once within AGAIN_MS and at Fit, and Home's line where it is not: said once, with the
// phone's Start. Neither after a stop, a failure or a reload, in another tab's turn or for a phone that is gone.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { App } from "../app/App";
import { renderIn, runningStore, started, type Harness } from "../test/harness";
import { CAME_BACK, CAME_BACK_SHORT } from "../model/status/status";
import {
  afterClosed,
  AGAIN_MS,
  awaitBack,
  CLOSED_LOCK_MS,
  LEFT_KEY,
  RUNNING_KEY,
  takeNote,
  thisPage,
  watchRunning,
} from "./closedPage";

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

/** The note of a page the browser closed while the phone `key` ran, which the page had started by itself just before:
 *  Home's line follows. */
const closed = (key: string) => ({ key, id: "closed", anew: true, back: Date.now() });

/** A phone that keeps its memory and has one, by its key. */
const saved = (h: Harness): string =>
  h.store.getState().library?.phones.find((p) => p.memory && p.why === null)?.key ?? "no such phone";

/** A page with a phone running, noted; its key. */
async function noted(): Promise<{ h: Harness; key: string }> {
  const h = await started();
  watchRunning(h.store);
  await h.store.getState().startPhone(saved(h));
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

/** What the next load of the tab finds: the note's phone, whether it runs again, and what the page `says` of that. */
async function nextLoad(type: string): Promise<{ key: string | undefined; back: boolean; says?: string }> {
  loadedBy(type);
  const note = takeNote();
  if (note === null) return { key: undefined, back: false };
  const h = await started();
  await afterClosed(h.store, note);
  const s = h.store.getState();
  expect(s.closedPhone).toBeNull();
  expect(s.goesOn).toBe(false);
  const says = s.notice?.text;
  return { key: note.key, back: s.phone?.key === note.key, ...(says === undefined ? {} : { says }) };
}

describe("the note of the running phone", () => {
  it("is found by the next load of a page that was told nothing, once, and leaves the entry's own state", async () => {
    const { key } = await noted();
    expect(await nextLoad("navigate")).toEqual({ key, back: true, says: CAME_BACK });
    expect(takeNote()).toBeNull();
    expect(window.history.state).toEqual({ other: 1 });
  });

  it("is found in a tab opened again from its session, whose storage is empty", async () => {
    const { key } = await noted();
    window.sessionStorage.clear();
    expect(await nextLoad("back_forward")).toEqual({ key, back: true, says: CAME_BACK });
  });

  it("goes when the phone fails", async () => {
    const { h } = await noted();
    act(() => {
      h.store.setState((s) => ({ phone: s.phone && { ...s.phone, state: { panicked: "gone" } } }));
    });
    expect(takeNote()).toBeNull();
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
    expect(await nextLoad("reload")).toEqual({ key, back: false });
    // the word of one page is not another's
    await noted();
    expect((await nextLoad("reload")).back).toBe(true);
  });

  it("is of a page left for the back-forward cache: its phone runs again at Back, not at its address opened anew", async () => {
    const { key } = await noted();
    leave(true);
    // back, and loaded again: that second leaving says nothing
    leave(false);
    // no browser closed it, and the words don't say so
    expect(await nextLoad("reload")).toEqual({ key, back: true, says: CAME_BACK_SHORT });
    await noted();
    leave(true);
    expect((await nextLoad("navigate")).back).toBe(false);
  });

  it("is of a page come back to twice within AGAIN_MS: its phone runs again each time", async () => {
    const h = await started();
    watchRunning(h.store);
    const key = saved(h);
    await afterClosed(h.store, { key, id: "closed", anew: false });
    leave(true);
    loadedBy("reload");
    const note = takeNote();
    if (note === null) throw new Error("no note");
    expect(note).toHaveProperty("back");
    const next = await started();
    awaitBack(next.store, note);
    expect(next.store.getState().goesOn).toBe(true);
    await afterClosed(next.store, note);
    expect(next.store.getState()).toMatchObject({ goesOn: false, closedPhone: null, phone: { key } });
  });

  it("is of a page that was left, though its word comes after the next load has read the note", async () => {
    await noted();
    loadedBy("navigate");
    const note = takeNote();
    if (note === null) throw new Error("no note");
    const h = await started();
    const after = afterClosed(h.store, note);
    leave(true);
    await after;
    expect(h.store.getState().closedPhone).toBeNull();
    expect(h.store.getState().phone).toBeNull();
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

describe("a phone whose page the browser closed", () => {
  const TALL = { fit: 1, real: null, tall: true };

  it("runs again by itself, said for a moment, from the start's view on", async () => {
    const h = await started();
    const key = saved(h);
    const note = { key, id: "closed", anew: false };
    awaitBack(h.store, note);
    renderIn(h, <App />);
    expect(screen.getByText("Starting the emulator…")).toBeInTheDocument();
    await act(() => afterClosed(h.store, note));
    const s = h.store.getState();
    expect(s.phone?.key).toBe(key);
    expect(s.goesOn).toBe(false);
    expect(screen.queryByText("Starting the emulator…")).toBeNull();
    // news that answers nothing: no toast over the page
    expect(s.notice).toMatchObject({ text: CAME_BACK, error: false, answers: false });
  });

  it("is shown at Fit, whatever size it had, until a size is chosen; the size it had is its own again after a Stop", async () => {
    const h = await started();
    watchRunning(h.store);
    const key = saved(h);
    h.deps.prefs.set(`ngfxe.size.${key}.tall`, "4+");
    h.deps.prefs.set(`ngfxe.size.${key}.wide`, "3+");
    await afterClosed(h.store, { key, id: "closed", anew: false });
    const size = () => h.store.getState().phone?.size;
    h.store.getState().placeScale(TALL, false);
    expect(size()).toBe("fit");
    h.store.getState().placeScale({ ...TALL, tall: false }, false);
    expect(size()).toBe("fit");
    h.store.getState().setScale(2);
    h.store.getState().placeScale(TALL, false);
    expect(size()).toEqual({ n: 4, above: true });
    act(() => {
      h.store.getState().stop(true);
    });
    await waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    await h.store.getState().startPhone(key);
    h.store.getState().placeScale(TALL, false);
    expect(size()).toEqual({ n: 4, above: true });
  });

  it("is not started so twice within AGAIN_MS: Home's line then; one a person started is", async () => {
    const first = await started();
    watchRunning(first.store);
    const key = saved(first);
    await afterClosed(first.store, { key, id: "closed", anew: false });
    loadedBy("reload");
    const again = takeNote();
    if (again === null) throw new Error("no note");
    expect(again.key).toBe(key);
    const second = await started();
    awaitBack(second.store, again);
    expect(second.store.getState().goesOn).toBe(false);
    await afterClosed(second.store, again);
    expect(second.store.getState().phone).toBeNull();
    expect(second.store.getState().closedPhone).toBe(key);
    // long enough after, it is
    const third = await started();
    await afterClosed(third.store, { ...again, back: Date.now() - AGAIN_MS });
    expect(third.store.getState().phone?.key).toBe(key);
    // started by the person, the note says nothing of the page's own start
    watchRunning(second.store);
    await second.store.getState().startPhone(key);
    expect(takeNote()).not.toHaveProperty("back");
  });

  it("is not started where it keeps no memory: Home's line", async () => {
    const h = await started();
    const key = h.store.getState().library?.phones.find((p) => !p.memory && p.why === null)?.key;
    if (key === undefined) throw new Error("the demo core lists a phone without a memory");
    await afterClosed(h.store, { key, id: "closed", anew: false });
    expect(h.store.getState().phone).toBeNull();
    expect(h.store.getState().closedPhone).toBe(key);
  });

  it("starts once its page is seen", async () => {
    const h = await started();
    const key = saved(h);
    const sight = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    const after = afterClosed(h.store, { key, id: "closed", anew: false });
    await new Promise((ok) => setTimeout(ok, 500));
    expect(h.store.getState().phone).toBeNull();
    sight.mockReturnValue("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    await after;
    expect(h.store.getState().phone?.key).toBe(key);
  });
});

describe("Home's line for a page the browser closed", () => {
  /** Home after such a close, the phone that ran being `key` (none: the first listed). */
  async function home(key?: string): Promise<Harness> {
    const h = await started();
    renderIn(h, <App />);
    await act(() => afterClosed(h.store, closed(key ?? h.store.getState().library?.phones[0]?.key ?? "")));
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
    await userEvent.click(within(line).getByRole("button", { name: /^Close the note about ./ }));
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
    const said = afterClosed(h.store, closed(key));
    await vi.advanceTimersByTimeAsync(CLOSED_LOCK_MS + 1000);
    await said;
    expect(h.store.getState().closedPhone).toBeNull();
    vi.useRealTimers();
    const r = await runningStore();
    await afterClosed(r.store, closed(r.store.getState().phone?.key ?? ""));
    expect(r.store.getState().closedPhone).toBeNull();
  });
});
