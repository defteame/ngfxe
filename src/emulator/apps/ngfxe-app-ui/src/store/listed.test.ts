// SPDX-License-Identifier: MPL-2.0
// What the phone's own list says of a program the queue sent (`./listed.ts`): it is there, or nobody has pressed a key for
// a minute and it isn't. The phone's files are open for that alone while something is waited for.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createStore } from "zustand/vanilla";

import type { Core, FilesView, ItemView, PhoneApp, PhoneStatus } from "../core/types";
import { LATE_MS, watchListed } from "./listed";
import type { AppState } from "./state";

const app = (name: string): PhoneApp => ({ id: name, name, files: [name], size: 1, marks: [], crc: 1 });
const listing = (...names: string[]): FilesView => ({
  key: "",
  state: "ready",
  source: "session",
  prebuilt: true,
  files: [],
  apps: names.map(app),
});
const item = (stage: ItemView["stage"], listed = true): ItemView => ({
  id: 1,
  files: ["bomber.jar"],
  title: "Bomber 2",
  kind: "a Java app",
  bytes: 1,
  routes: [{ via: "infrared", words: "", before: [], after: [], ...(listed ? { listed } : {}) }],
  route: 0,
  stage,
  warnings: [],
});
const SENT: ItemView["stage"] = { stage: "sent", ask: { what: "inbox" }, late: false };
const LATE: ItemView["stage"] = { ...SENT, late: true };

/** A running phone whose queue and list the test sets. */
function phone() {
  let status: (s: PhoneStatus) => void = () => undefined;
  const core = {
    on: (event: string, f: (s: PhoneStatus) => void) => {
      if (event === "status") status = f;
      return () => undefined;
    },
    openFiles: () => undefined,
  } as unknown as Core;
  const closed = vi.fn();
  const watchFiles = vi.fn(() => closed);
  const store = createStore(
    () =>
      ({
        phone: { key: "a", state: "running" },
        content: { view: null, open: true },
        phoneFiles: {},
        watchFiles,
        readDrives: () => Promise.resolve(),
      }) as unknown as AppState,
  );
  const tell = vi.fn();
  watchListed(core, store, tell);
  return {
    tell,
    closed,
    watchFiles,
    queue: (i: ItemView | null, open = true) => {
      const { content } = store.getState();
      store.setState({ content: { ...content, open, view: { phone: "", items: i ? [i] : [] } } });
    },
    lists: (...names: string[]) => {
      store.setState({
        phoneFiles: { "": { view: listing(...names), drives: {} } } as unknown as AppState["phoneFiles"],
      });
    },
    key: () => {
      status({ keys_down: [0] } as unknown as PhoneStatus);
    },
    paused: () => {
      store.setState({ phone: { key: "a", state: "paused" } as unknown as AppState["phone"] });
    },
  };
}

describe("a program sent to the phone", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("is installed once the phone's list has it, which was read before it went", () => {
    const p = phone();
    p.queue(item({ stage: "checked" }));
    expect(p.watchFiles).toHaveBeenCalledWith("");
    p.lists("Chess");
    p.queue(item({ stage: "sending", done: 1, total: 2 }));
    p.queue(item(SENT));
    p.lists("Chess");
    expect(p.tell).not.toHaveBeenCalled();
    p.lists("Bomber 2", "Chess");
    expect(p.tell.mock.calls).toEqual([[1, true]]);
    p.queue(item({ stage: "installed", words: "" }));
    expect(p.closed).toHaveBeenCalledOnce();
    vi.advanceTimersByTime(2 * LATE_MS);
    expect(p.tell).toHaveBeenCalledOnce();
  });

  it("is late after a minute without a key of a running phone, and is still found while the queue is shown", () => {
    const p = phone();
    p.queue(item({ stage: "checked" }));
    p.lists("Chess");
    p.queue(item(SENT));
    vi.advanceTimersByTime(LATE_MS - 5_000);
    p.key();
    vi.advanceTimersByTime(LATE_MS - 5_000);
    expect(p.tell).not.toHaveBeenCalled();
    vi.advanceTimersByTime(5_000);
    expect(p.tell.mock.calls).toEqual([[1, false]]);
    p.queue(item(LATE), false);
    expect(p.closed).toHaveBeenCalledOnce();
    // what the phone had before is known still
    p.queue(item(LATE));
    p.lists("Bomber 2", "Chess");
    expect(p.tell).toHaveBeenLastCalledWith(1, true);
  });

  it("isn't late on a phone whose list can't be read", () => {
    const p = phone();
    p.queue(item({ stage: "checked" }));
    p.queue(item(SENT));
    vi.advanceTimersByTime(3 * LATE_MS);
    expect(p.tell).not.toHaveBeenCalled();
    // it can now: the minute begins
    p.lists("Chess");
    vi.advanceTimersByTime(LATE_MS - 5_000);
    expect(p.tell).not.toHaveBeenCalled();
    vi.advanceTimersByTime(5_000);
    expect(p.tell.mock.calls).toEqual([[1, false]]);
  });

  it("isn't late while the phone is paused", () => {
    const p = phone();
    p.lists("Chess");
    p.queue(item(SENT));
    p.paused();
    vi.advanceTimersByTime(3 * LATE_MS);
    expect(p.tell).not.toHaveBeenCalled();
  });

  it("reads nothing for what the queue settles by itself", () => {
    const p = phone();
    p.queue(item({ stage: "sending", done: 1, total: 2 }, false));
    expect(p.watchFiles).not.toHaveBeenCalled();
  });
});
