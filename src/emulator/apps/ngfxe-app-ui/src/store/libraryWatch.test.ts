// SPDX-License-Identifier: MPL-2.0
// The list of phones kept current with no Refresh (`Deps.library`): read again where it may have changed outside this
// tab (never under a running phone), and this tab's own changes told to the other tabs, never its reads for theirs.

import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../core/mock";
import { fakeDeps, running } from "../test/harness";
import type { LibraryWatch } from "./state";
import { createAppStore, listingMark } from "./store";

const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

/** A watch the test drives: `outside()` says the list may have changed elsewhere; `told` counts this tab's changes. */
function fakeWatch(): LibraryWatch & { told: number; outside(): void } {
  const fs = new Set<() => void>();
  const w = {
    told: 0,
    changed() {
      w.told++;
    },
    onOutside(f: () => void) {
      fs.add(f);
      return () => {
        fs.delete(f);
      };
    },
    outside() {
      for (const f of fs) f();
    },
  };
  return w;
}

async function startedWith(library: ReturnType<typeof fakeWatch>) {
  const core = createMockCore({ tickMs: 20 });
  const store = createAppStore(core, { ...fakeDeps(), library });
  await store.getState().start();
  await wait(5);
  return { core, store };
}

describe("the list of phones with no Refresh", () => {
  it("is read again when it may have changed outside the tab, and that read is not told back", async () => {
    const library = fakeWatch();
    const { core, store } = await startedWith(library);
    // the read finds what another tab added meanwhile
    const reads = vi.spyOn(core, "refresh").mockImplementation(() => {
      core.importFiles([{ file: new File(["x"], "theirs.nor"), path: "theirs.nor" }], "images");
    });
    library.outside();
    expect(reads).toHaveBeenCalledTimes(1);
    await wait(5);
    expect(store.getState().library?.images.some((i) => i.key === "images/theirs.nor")).toBe(true);
    // the tab's first listing and its read for another tab's change are no change of its own to tell
    expect(library.told).toBe(0);
  });

  it("tells the other tabs when this tab changes the list, once it is listed", async () => {
    const library = fakeWatch();
    const { store } = await startedWith(library);
    const mark = () => {
      const lib = store.getState().library;
      if (lib === null) throw new Error("no listing");
      return listingMark(lib);
    };
    const before = mark();
    store.getState().importFiles([{ file: new File(["x"], "new.nor"), path: "new.nor" }], "images");
    await wait(5);
    expect(mark()).not.toBe(before);
    expect(library.told).toBe(1);
    store.getState().remove("images/new.nor");
    await wait(5);
    expect(library.told).toBe(2);
    // a read that finds nothing new tells nothing
    store.getState().refresh();
    await wait(5);
    expect(library.told).toBe(2);
  });

  it("is left alone while a phone runs", async () => {
    const library = fakeWatch();
    const { core, store } = await startedWith(library);
    await store.getState().powerOn();
    await running({ core, store, deps: fakeDeps() });
    const reads = vi.spyOn(core, "refresh");
    library.outside();
    expect(reads).not.toHaveBeenCalled();
  });
});
