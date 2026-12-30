// SPDX-License-Identifier: MPL-2.0
// A phone the program was ended in goes on by itself as the page starts, from the moment it was left in (`Ready`'s
// `resume`, `CoreInfo.left`): once, as soon as the library lists it, and no other phone in its place.

import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import type { Core, Library } from "../core/types";
import { fakeDeps, running } from "../test/harness";
import { createAppStore } from "./store";

/** A page over the demo core, which names `left`; `first`: what its library lists at the start. */
async function pageOf(left: string | null, first?: (whole: Library) => Library) {
  const core: Core = createMockCore({ tickMs: 20 });
  const ready = await core.ready();
  vi.spyOn(core, "ready").mockResolvedValue({ ...ready, left });
  const whole = await core.library();
  if (first) vi.spyOn(core, "library").mockResolvedValueOnce(first(whole));
  const open = vi.spyOn(core, "open");
  const store = createAppStore(core, fakeDeps());
  await store.getState().start();
  return { core, store, open, whole };
}

const KEY = (l: Library): string => l.phones[0]?.key ?? "";

describe("a phone the program was ended in", () => {
  it("is none where the core names none, as in the browser and the desktop app: nothing starts by itself", async () => {
    const h = await pageOf(null);
    expect(h.whole.phones.length).toBeGreaterThan(0);
    h.core.refresh();
    await new Promise((ok) => setTimeout(ok, 30));
    expect(h.open).not.toHaveBeenCalled();
    expect(h.store.getState().goesOn).toBe(false);
    expect(h.store.getState().phone).toBeNull();
  });

  it("goes on from the moment it was left in", async () => {
    const { whole } = await pageOf(null);
    const h = await pageOf(KEY(whole));
    await running({ ...h, deps: fakeDeps() });
    expect(h.open).toHaveBeenCalledTimes(1);
    expect(h.open.mock.calls[0]?.[0]).toBe(KEY(whole));
    expect(h.open.mock.calls[0]?.[2]).toBe("resume");
  });

  it("waits until the library lists it", async () => {
    const { whole } = await pageOf(null);
    const h = await pageOf(KEY(whole), (l) => ({ ...l, phones: [], busy: true }));
    await new Promise((ok) => setTimeout(ok, 30));
    expect(h.open).not.toHaveBeenCalled();
    // the start's view stays meanwhile
    expect(h.store.getState().goesOn).toBe(true);
    h.core.refresh();
    await vi.waitFor(() => {
      expect(h.open).toHaveBeenCalledTimes(1);
    });
    expect(h.open.mock.calls[0]?.[2]).toBe("resume");
    await vi.waitFor(() => {
      expect(h.store.getState().goesOn).toBe(false);
    });
    // once: a later listing starts nothing
    h.store.getState().stop(true);
    await vi.waitFor(() => {
      expect(h.store.getState().phone).toBeNull();
    });
    h.core.refresh();
    await new Promise((ok) => setTimeout(ok, 30));
    expect(h.open).toHaveBeenCalledTimes(1);
  });

  it("is not looked for once the library is whole without it", async () => {
    const h = await pageOf("gone");
    h.core.refresh();
    await new Promise((ok) => setTimeout(ok, 30));
    expect(h.open).not.toHaveBeenCalled();
    expect(h.store.getState().goesOn).toBe(false);
    expect(h.store.getState().message).toBeNull();
  });
});
