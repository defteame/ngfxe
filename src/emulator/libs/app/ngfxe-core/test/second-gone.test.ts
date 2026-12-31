// SPDX-License-Identifier: MPL-2.0
// A second worker that was gone while a phone ran: the core stops and says why, and the cores this page makes after
// that have none, for as long as it is open. Until then the page says which cores may have one, and watches each.

import { afterEach, expect, it, vi } from "vitest";

import type { CoreOptions } from "../src/index.ts";

/** The workers the page started. */
const started: Fake[] = [];

class Fake {
  readonly name: string;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  readonly postMessage = vi.fn();
  readonly terminate = vi.fn();
  readonly addEventListener = vi.fn();
  constructor(_: URL, { name }: { name: string }) {
    this.name = name;
    started.push(this);
  }
}

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A page's cores of `family`, each of which stops with a message: whether its worker may start a second one, and what
 *  the page hears. */
async function page(family: string): Promise<(message: string) => { second: boolean; said: string }> {
  vi.stubGlobal("Worker", Fake);
  vi.resetModules();
  const { PROTOCOL, createCore } = await import("../src/index.ts");
  return (message) => {
    const core = createCore({ family, sounds: false });
    let said = "";
    core.on("dead", (e) => (said = e.message));
    const worker = started.at(-1);
    worker?.onmessage?.({ data: { protocol: PROTOCOL, event: { type: "panic", message } } });
    return { second: worker?.name.split(" ").includes("nosecond") === false, said };
  };
}

it("is there for every family or for none, and in the places a family names for that family alone", async () => {
  vi.stubGlobal("Worker", Fake);
  vi.resetModules();
  const { createCore } = await import("../src/index.ts");
  const second = (family: string, secondCore?: CoreOptions["secondCore"]) => {
    createCore({ family, sounds: false, ...(secondCore === undefined ? {} : { secondCore }) });
    return started.at(-1)?.name.split(" ").includes("nosecond") === false;
  };
  const both = (secondCore?: CoreOptions["secondCore"]) => [second("tiku", secondCore), second("wd2", secondCore)];
  expect(both()).toEqual([true, true]);
  expect(both(true)).toEqual([true, true]);
  expect(both("android")).toEqual([true, false]);
  expect(both("safari")).toEqual([true, false]);
  expect(both("firefox")).toEqual([true, true]);
  expect(both("ios")).toEqual([false, false]);
  expect(both("other")).toEqual([false, false]);
  expect(both(false)).toEqual([false, false]);
});

it("is as many as a person fixed, and a worker without one knows why", async () => {
  vi.stubGlobal("Worker", Fake);
  vi.resetModules();
  const { createCore } = await import("../src/index.ts");
  const words = (secondCore: CoreOptions["secondCore"], family = "wd2") => {
    createCore({ family, sounds: false, ...(secondCore === undefined ? {} : { secondCore }) });
    return started.at(-1)?.name;
  };
  expect(words(undefined)).toBe("ngfxe-core-lle");
  expect(words(1)).toBe("ngfxe-core-lle nosecond");
  expect(words(false)).toBe("ngfxe-core-lle nosecond");
  expect(words(2)).toBe("ngfxe-core-lle threads=2");
  expect(words(3)).toBe("ngfxe-core-lle threads=3");
  expect(words("engine")).toBe("ngfxe-core-lle second=engine");
  expect(words("safari")).toBe("ngfxe-core-lle nosecond why=browser");
  expect(words("safari", "tiku")).toBe("ngfxe-core-lle");
  expect(words("other", "tiku")).toBe("ngfxe-core-lle nosecond why=browser");
});

it("wants eight processors for a phone of several parts, where nobody asked for one by name", async () => {
  vi.stubGlobal("Worker", Fake);
  vi.resetModules();
  const { createCore } = await import("../src/index.ts");
  const words = (hardwareConcurrency: number, secondCore: CoreOptions["secondCore"], family?: string) => {
    vi.stubGlobal("navigator", { hardwareConcurrency });
    createCore({ sounds: false, ...(family && { family }), ...(secondCore === undefined ? {} : { secondCore }) });
    return started.at(-1)?.name;
  };
  const alone = "ngfxe-core-lle nosecond why=few";
  expect([7, 8].map((n) => words(n, "chromium", "upp-omap1"))).toEqual([alone, "ngfxe-core-lle"]);
  expect(["tiku", "wd2"].map((family) => words(2, "chromium", family))).toEqual(["ngfxe-core-lle", "ngfxe-core-lle"]);
  expect(words(2, "chromium")).toBe(words(2, true));
  expect(words(2, true, "upp-omap1")).toBe("ngfxe-core-lle");
  expect(words(2, 3, "upp-omap1")).toBe("ngfxe-core-lle threads=3");
  expect(words(2, "modem", "upp-omap1")).toBe("ngfxe-core-lle second=modem");
  expect(words(8, "android", "upp-omap1")).toBe("ngfxe-core-lle nosecond why=browser");
  // Safari says 8 for a Mac that has 8 or more, 4 for every other
  expect([4, 8].map((n) => words(n, "safari", "upp-omap1"))).toEqual([alone, "ngfxe-core-lle"]);
  expect(words(8, "ios", "upp-omap1")).toBe("ngfxe-core-lle nosecond why=browser");
});

it.each([
  ["tiku", "the A-DSP's processor core is gone"],
  ["wd2", "the DSP's processor core is gone"],
])("is said, and not started again on this page: %s", async (family, words) => {
  const stopped = await page(family);
  const other = "a fault of another kind";
  const first = stopped(other);
  expect(first.second).toBe(true);
  expect(first.said).toContain(other);
  // the page hears of its second worker (`watchSecond`)
  expect(started.at(-1)?.addEventListener).toHaveBeenCalledWith("message", expect.any(Function));
  const gone = stopped(`panicked at line.rs:229: ${words}`);
  expect(gone.second).toBe(true);
  expect(gone.said).toContain(words);
  expect(stopped(other).second).toBe(false);
  expect(stopped(other).second).toBe(false);
  expect(started.at(-1)?.name).toContain("nosecond why=lost");
});
