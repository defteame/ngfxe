// SPDX-License-Identifier: MPL-2.0
// What is said while the browser's database answers nothing the core asks: in place of the starting page's words, in
// Home's status line, in the strip under a phone that is starting, and in a toast of one that runs; gone when an answer
// comes, and never without the core's word for it.

import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import type { Core, CoreEvents, CoreInfo } from "../../core/types";
import { createAppStore } from "../../store/store";
import { fakeDeps, renderIn, runningStore, started } from "../../test/harness";

const WORDS = "The browser's storage doesn't answer. Close this tab, then open ngfxe in a new one.";
const UNSAVED =
  "The browser's storage doesn't answer, so this phone isn't being saved. Close this tab, then open ngfxe in a new one.";
const STARTS = "Starting the emulator…";

/** The words where everything said of a phone stands: in the strip at its stage's foot. */
async function inStrip(): Promise<HTMLElement> {
  const words = await screen.findByText(WORDS);
  expect(words.closest("[data-note-strip]")).not.toBeNull();
  return words;
}

/** `core`, whose `storageSilent` the test says (`say`), and whose start it holds until `ready` where `held`. */
function told(core: Core, held = false) {
  const listeners: ((silent: boolean) => void)[] = [];
  let ready: () => void = () => undefined;
  const waits = held ? new Promise<void>((ok) => (ready = ok)) : Promise.resolve();
  const on = core.on.bind(core);
  const start = core.ready.bind(core);
  const taught: Core = Object.assign(core, {
    on<K extends keyof CoreEvents>(event: K, cb: (e: CoreEvents[K]) => void) {
      if (event !== "storageSilent") return on(event, cb);
      listeners.push(cb as (silent: boolean) => void);
      return () => undefined;
    },
    ready: (): Promise<CoreInfo> => waits.then(start),
  });
  return {
    core: taught,
    ready,
    say(silent: boolean) {
      act(() => {
        for (const f of listeners) f(silent);
      });
    },
  };
}

describe("the browser's storage silent", () => {
  it("is said while the page starts, until an answer comes", async () => {
    const t = told(createMockCore({ tickMs: 20 }), true);
    const store = createAppStore(t.core, fakeDeps());
    renderIn({ core: t.core, store, deps: fakeDeps() }, <App />);
    void store.getState().start();
    expect(screen.getByText(STARTS)).toBeVisible();
    expect(screen.queryByText(WORDS)).toBeNull();
    t.say(true);
    expect(screen.getByRole("status")).toHaveTextContent(WORDS);
    expect(screen.queryByText(STARTS)).toBeNull();
    t.say(false);
    expect(screen.getByText(STARTS)).toBeVisible();
    expect(screen.queryByText(WORDS)).toBeNull();
    // the answer that came is the start's: Home follows
    t.ready();
    await screen.findByRole("list", { name: "Phone instances" });
    expect(screen.queryByText(WORDS)).toBeNull();
  });

  it("is said in the strip of a phone that starts, and not of one that runs", async () => {
    // the demo's phone stays at its start (`silent`), as one whose files don't come
    const t = told(createMockCore({ tickMs: 20, storage: "silent" }));
    const h = await started({ tickMs: 20 }, t.core);
    renderIn(h, <App />);
    act(() => {
      void h.store.getState().powerOn();
    });
    await screen.findByRole("application");
    expect(screen.queryByText(WORDS)).toBeNull();
    t.say(true);
    expect(await inStrip()).toBeVisible();
    t.say(false);
    expect(screen.queryByText(WORDS)).toBeNull();
    t.say(true);
    expect(await inStrip()).toBeVisible();
    // its files came, and nothing after them: running, it is said not to be saved
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, state: "running" } });
    });
    expect(screen.queryByText(WORDS)).toBeNull();
    expect(await screen.findByText(UNSAVED)).toBeVisible();
    t.say(false);
    await waitFor(() => {
      expect(screen.queryByText(UNSAVED)).toBeNull();
    });
  });

  it("is said in the strip of a phone started while the storage is silent already", async () => {
    const t = told(createMockCore({ tickMs: 20, storage: "silent" }));
    const h = await started({ tickMs: 20 }, t.core);
    renderIn(h, <App />);
    t.say(true);
    act(() => {
      void h.store.getState().powerOn();
    });
    await screen.findByRole("application");
    expect(await inStrip()).toBeVisible();
  });

  it("is said of a phone that runs, which isn't being saved, until an answer comes", async () => {
    const t = told(createMockCore({ tickMs: 20 }));
    const h = await runningStore(undefined, { core: t.core });
    renderIn(h, <App />);
    await screen.findByRole("application");
    expect(screen.queryByText(UNSAVED)).toBeNull();
    t.say(true);
    expect(await screen.findByText(UNSAVED)).toBeVisible();
    expect(screen.queryByText(WORDS)).toBeNull();
    t.say(false);
    await waitFor(() => {
      expect(screen.queryByText(UNSAVED)).toBeNull();
    });
  });

  it("is said on Home, and never where the core does not say it", async () => {
    const t = told(createMockCore({ tickMs: 20 }));
    const h = await started({ tickMs: 20 }, t.core);
    renderIn(h, <App />);
    await screen.findByRole("list", { name: "Phone instances" });
    expect(screen.queryByText(WORDS)).toBeNull();
    // in the status line, whatever that had to say, and never at the page's top, where it may be scrolled out of sight
    act(() => {
      h.store.setState({ message: { text: "Loading LLE…", error: false } });
    });
    const bar = document.querySelector<HTMLElement>("[data-status-bar]");
    if (bar === null) throw new Error("no status bar");
    t.say(true);
    expect(within(bar).getByRole("status")).toHaveTextContent(WORDS);
    expect(bar).not.toHaveAttribute("data-status-bar-away");
    expect(screen.getAllByText(WORDS)).toHaveLength(1);
    expect(screen.queryByText("Loading LLE…")).toBeNull();
    t.say(false);
    expect(screen.queryByText(WORDS)).toBeNull();
    expect(within(bar).getByRole("status")).toHaveTextContent("Loading LLE…");
    // with nothing else to say the bar stands for them alone
    act(() => {
      h.store.setState({ message: null });
    });
    expect(bar).toHaveAttribute("data-status-bar-away");
    t.say(true);
    expect(bar).not.toHaveAttribute("data-status-bar-away");
  });
});
