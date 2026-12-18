// SPDX-License-Identifier: MPL-2.0
// What *Storage…* counts beside the core: the service worker's caches (Offline files) by their own bytes, never the
// browser's figure for them, which after *Clear all data* went on counting caches long gone.

import { afterEach, describe, expect, it } from "vitest";

import { browserUse } from "./browserStorage";

/** A cache of answers whose bodies are these lengths. */
function cacheOf(lengths: number[]) {
  const answers = lengths.map((n, i) => [new Request(`https://example.test/${String(i)}`), n] as const);
  return {
    keys: () => Promise.resolve(answers.map(([req]) => req)),
    match: (req: Request) => {
      const found = answers.find(([r]) => r.url === req.url);
      return Promise.resolve(found ? new Response(new Uint8Array(found[1])) : undefined);
    },
  };
}

const had = {
  storage: Object.getOwnPropertyDescriptor(navigator, "storage"),
  caches: Object.getOwnPropertyDescriptor(globalThis, "caches"),
};

afterEach(() => {
  for (const [name, on, d] of [
    ["storage", navigator, had.storage],
    ["caches", globalThis, had.caches],
  ] as const) {
    if (d) Object.defineProperty(on, name, d);
    else Reflect.deleteProperty(on, name);
  }
});

describe("the browser's share of Storage", () => {
  it("counts the offline files by the caches' own bytes, not the browser's stale figure", async () => {
    const stores = new Map([
      ["app-1", cacheOf([1000, 2345])],
      ["sounds-1", cacheOf([5])],
    ]);
    Object.defineProperty(globalThis, "caches", {
      configurable: true,
      value: {
        keys: () => Promise.resolve([...stores.keys()]),
        open: (name: string) => Promise.resolve(stores.get(name)),
      },
    });
    Object.defineProperty(navigator, "storage", {
      configurable: true,
      value: {
        // the browser's figure for the caches, as Chrome gave it after the caches were cleared and filled again
        estimate: () =>
          Promise.resolve({ usage: 80_000_000, quota: 10_800_000_000, usageDetails: { caches: 71_400_000 } }),
        getDirectory: () => Promise.reject(new Error("no file system here")),
      },
    });
    const use = await browserUse();
    expect(use?.offline).toBe(1000 + 2345 + 5);
    expect([use?.usage, use?.quota]).toEqual([80_000_000, 10_800_000_000]);
  });

  it("counts none where the page has no caches", async () => {
    Reflect.deleteProperty(globalThis, "caches");
    Object.defineProperty(navigator, "storage", {
      configurable: true,
      value: {
        estimate: () => Promise.resolve({ usage: 10, quota: 100, usageDetails: { caches: 7 } }),
        getDirectory: () => Promise.reject(new Error("no file system here")),
      },
    });
    expect((await browserUse())?.offline).toBe(0);
  });
});
