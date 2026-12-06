// SPDX-License-Identifier: MPL-2.0
// The Logs section's slice of the store (`./log.ts`).

import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import type { Core } from "../core/types";
import { varies } from "../model/log/book";
import { fakeDeps } from "../test/harness";
import { DEV_DETAILS_KEY, stampOf } from "./log";
import { createAppStore } from "./store";

const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const L1C = (v: string) =>
  `[L1c] fake.FAKEWAKE (+0x042): wrote 0x${v}, bits 0x00003870 are outside the declared contract 0x0000000F  (pc=0x0001F491)`;

/** The demo core with its `log` events in the test's hand, and the frames the store asks for held until given. */
async function held() {
  const core = createMockCore({ tickMs: 20 });
  const listeners: ((lines: string[]) => void)[] = [];
  const on = ((event: string, cb: (payload: unknown) => void) => {
    if (event === "log") listeners.push(cb);
    return core.on(event as "library", cb);
  }) as Core["on"];
  const print = (lines: string[]) => {
    for (const l of listeners) l(lines);
  };
  const frames: (() => void)[] = [];
  const deps = { ...fakeDeps(), frame: (f: () => void) => void frames.push(f) };
  const store = createAppStore({ ...core, on }, deps);
  await store.getState().start();
  await store.getState().powerOn();
  for (let i = 0; i < 200 && store.getState().phone?.state !== "running"; i++) await wait(10);
  for (const f of frames.splice(0)) f();
  return { store, deps, frames, print };
}

describe("Developer lines", () => {
  it("is off unless chosen, and kept for this browser", () => {
    const deps = fakeDeps();
    const store = createAppStore(createMockCore(), deps);
    expect(store.getState().devDetails).toBe(false);
    store.getState().setDevDetails(true);
    expect(store.getState().devDetails).toBe(true);
    expect(deps.stored.get(DEV_DETAILS_KEY)).toBe("on");
    // the next page in this browser
    expect(createAppStore(createMockCore(), deps).getState().devDetails).toBe(true);
    store.getState().setDevDetails(false);
    expect(deps.stored.get(DEV_DETAILS_KEY)).toBe("off");
    expect(createAppStore(createMockCore(), deps).getState().devDetails).toBe(false);
  });

  it("reads anything but `on` as off (a store that kept nothing, or a word it does not know)", () => {
    const deps = fakeDeps();
    deps.stored.set(DEV_DETAILS_KEY, "yes");
    expect(createAppStore(createMockCore(), deps).getState().devDetails).toBe(false);
  });
});

describe("the log's book in the store", () => {
  it("takes every line as it comes and tells its view once a frame, however many come", async () => {
    const { store, frames, print } = await held();
    const book = store.getState().logBook;
    const lines0 = book.lines;
    const v0 = book.version();
    for (let i = 0; i < 5000; i++) print([L1C(i % 2 === 0 ? "0000387E" : "0000FFFF")]);
    // counted as they came (the page's own tail keeps 400 of them), the view not told yet
    expect(book.lines - lines0).toBe(5000);
    expect(book.version()).toBe(v0);
    expect(frames).toHaveLength(1);
    frames.splice(0)[0]?.();
    expect(book.version()).toBe(v0 + 1);
    const e = book.entries().find((x) => x.dev);
    expect(e?.count).toBe(5000);
    expect([...(e?.values ?? [])]).toEqual([
      ["0x0000387E", 2500],
      ["0x0000FFFF", 2500],
    ]);
  });

  it("gives Copy and Save every line as it came, developer's and repeated ones too, none collapsed", async () => {
    const { store, deps, frames, print } = await held();
    print(["NET  the phone rings", L1C("0000387E"), L1C("0000387E"), L1C("0000FFFF"), "NET  the phone rings"]);
    for (const f of frames.splice(0)) f();
    const text = store.getState().logText();
    expect(text).toBe(
      [
        "demo: the machine is a test pattern; the keys are echoed on the screen",
        "NET  the phone rings",
        L1C("0000387E"),
        L1C("0000387E"),
        L1C("0000FFFF"),
        "NET  the phone rings",
      ].join("\n") + "\n",
    );
    store.getState().saveLog();
    const saved = deps.saved.at(-1);
    expect(saved?.name).toMatch(/^.+-log-\d{8}-\d{6}\.txt$/);
    expect(saved?.name.startsWith(`${store.getState().phone?.key ?? "?"}-log-`)).toBe(true);
    expect(await saved?.blob.text()).toBe(text);
  });

  it("says first in Copy's text when older lines are no longer kept", async () => {
    const { store, print } = await held();
    for (let i = 0; i < 20_010; i++) print([`line ${i}`]);
    const text = store.getState().logText().split("\n");
    expect(text[0]).toMatch(
      /^\(11 earlier lines dropped; the full log is session\.log in the exported phone folder\)$/,
    );
    expect(text[1]).toBe("line 10");
    expect(text.at(-2)).toBe("line 20009");
  });

  it("takes the demo machine's wake-up checks as the developer's lines, one register's in one group", async () => {
    const store = createAppStore(createMockCore({ tickMs: 5, checks: true }), fakeDeps());
    await store.getState().start();
    await store.getState().powerOn();
    await vi.waitFor(
      () => {
        expect(store.getState().logBook.devLines).toBeGreaterThanOrEqual(10);
      },
      { timeout: 10_000 },
    );
    const dev = store
      .getState()
      .logBook.entries()
      .filter((e) => e.dev);
    // the reserved hole's read once, then the register's contract checks under their first
    expect(dev.map((e) => e.text.slice(0, 5))).toEqual(["[reg]", "[L1c]"]);
    expect(dev[0]?.count).toBe(1);
    expect(dev[1] && varies(dev[1])).toBe(true);
    expect(
      store
        .getState()
        .logBook.entries()
        .some((e) => !e.dev),
    ).toBe(true);
    store.getState().stop(true);
  });

  it("starts again with a new session", async () => {
    const { store, frames, print } = await held();
    print([L1C("0000387E")]);
    await store.getState().restart("kept");
    for (const f of frames.splice(0)) f();
    await wait(50);
    for (const f of frames.splice(0)) f();
    const book = store.getState().logBook;
    expect(book.devLines).toBe(0);
    expect(book.entries().map((e) => e.text)).toEqual([
      "demo: the machine is a test pattern; the keys are echoed on the screen",
    ]);
  });
});

describe("a saved log's name", () => {
  it("is stamped with the page's local time", () => {
    const at = new Date(2026, 10, 3, 9, 5, 7).getTime();
    expect(stampOf(at)).toBe("20261103-090507");
  });
});
