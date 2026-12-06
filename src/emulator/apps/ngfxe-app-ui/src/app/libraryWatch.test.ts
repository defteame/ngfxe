// SPDX-License-Identifier: MPL-2.0
// The page's watch over the list of phones (`./libraryWatch.ts`): the page back in view or its window focused again,
// and another tab's change, each asking for a read at most once every `READ_GAP_MS` (one asked sooner told when the
// time is up); a hidden tab waits until it is shown; this tab's change told on the channel.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LIBRARY_CHANNEL, libraryWatch, READ_GAP_MS, type WatchHost } from "./libraryWatch";

/** The channels the page opened, by name: a message posted on one reaches the others. */
const opened: FakeChannel[] = [];
class FakeChannel {
  onmessage: ((e: MessageEvent) => void) | null = null;
  closed = false;
  readonly name: string;
  constructor(name: string) {
    this.name = name;
    opened.push(this);
  }
  postMessage(data: unknown): void {
    for (const c of opened) {
      if (c !== this && c.name === this.name && !c.closed) c.onmessage?.({ data } as MessageEvent);
    }
  }
  close(): void {
    this.closed = true;
  }
}

/** A window the test drives: its visibility, its focus, its timers (the test's fake ones). */
function fakeHost() {
  const doc = new EventTarget() as EventTarget & { visibilityState: DocumentVisibilityState };
  doc.visibilityState = "visible";
  const win = new EventTarget();
  const host = {
    document: doc,
    addEventListener: (t: "focus", f: () => void) => {
      win.addEventListener(t, f);
    },
    removeEventListener: (t: "focus", f: () => void) => {
      win.removeEventListener(t, f);
    },
    BroadcastChannel: FakeChannel as unknown as typeof BroadcastChannel,
    setTimeout: (f: () => void, ms: number) => setTimeout(f, ms) as unknown as number,
    clearTimeout: (id: number) => {
      clearTimeout(id);
    },
  } satisfies WatchHost;
  return {
    host,
    focus: () => win.dispatchEvent(new Event("focus")),
    show: (state: DocumentVisibilityState) => {
      doc.visibilityState = state;
      doc.dispatchEvent(new Event("visibilitychange"));
    },
  };
}

beforeEach(() => {
  vi.useFakeTimers();
  opened.length = 0;
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the list's watch", () => {
  it("asks for a read when the page comes back, once for a focus and a show together, the last never lost", () => {
    const page = fakeHost();
    const watch = libraryWatch(page.host, () => Date.now());
    const reads = vi.fn();
    watch.onOutside(reads);
    page.show("hidden");
    expect(reads).not.toHaveBeenCalled();
    page.show("visible");
    page.focus();
    expect(reads).toHaveBeenCalledTimes(1);
    // the focus within the gap: read once the gap is up, not twice
    vi.advanceTimersByTime(READ_GAP_MS);
    expect(reads).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(READ_GAP_MS * 3);
    expect(reads).toHaveBeenCalledTimes(2);
    watch.dispose();
    page.focus();
    expect(reads).toHaveBeenCalledTimes(2);
  });

  it("tells the origin's other tabs of this tab's change; a hidden one reads when it is shown", () => {
    const one = fakeHost();
    const other = fakeHost();
    const mine = libraryWatch(one.host, () => Date.now());
    const theirs = libraryWatch(other.host, () => Date.now());
    const mineRead = vi.fn();
    const theirsRead = vi.fn();
    mine.onOutside(mineRead);
    theirs.onOutside(theirsRead);
    expect(opened.map((c) => c.name)).toEqual([LIBRARY_CHANNEL, LIBRARY_CHANNEL]);
    mine.changed();
    expect(theirsRead).toHaveBeenCalledTimes(1);
    expect(mineRead).not.toHaveBeenCalled();
    // the other tab hidden: nothing until it is shown
    vi.advanceTimersByTime(READ_GAP_MS);
    other.show("hidden");
    mine.changed();
    vi.advanceTimersByTime(READ_GAP_MS);
    expect(theirsRead).toHaveBeenCalledTimes(1);
    other.show("visible");
    expect(theirsRead).toHaveBeenCalledTimes(2);
    theirs.dispose();
    expect(opened[1]?.closed).toBe(true);
    mine.dispose();
  });
});
