// SPDX-License-Identifier: MPL-2.0
// The service worker's takeover: it ends whether or not the browser's claim does, after the old builds' caches went.

import { describe, expect, it, vi } from "vitest";

import { cacheName } from "../model/pwa/routes";
import { takeOver } from "./taking";

const NOW = "00000000000000aa";
const OLD = "00000000000000bb";

/** A cache storage holding `names`, and what happened in order. */
function storage(...names: string[]) {
  const done: string[] = [];
  const caches = {
    keys: () => Promise.resolve([...names]),
    delete: (k: string) => {
      done.push(`drop ${k}`);
      names.splice(names.indexOf(k), 1);
      return Promise.resolve(true);
    },
  };
  return { caches, names, done };
}

describe("the takeover", () => {
  it("is over while the claim is not", async () => {
    const { caches } = storage(cacheName(NOW));
    const claim = vi.fn(() => new Promise<void>(() => undefined));
    await takeOver(caches, NOW, claim);
    expect(claim).toHaveBeenCalledTimes(1);
  });

  it("drops the other builds' caches first, and nothing of another program's", async () => {
    const { caches, names, done } = storage(cacheName(OLD), cacheName(NOW), "another");
    await takeOver(caches, NOW, () => {
      done.push("claim");
      return Promise.resolve();
    });
    expect(done).toEqual([`drop ${cacheName(OLD)}`, "claim"]);
    expect(names).toEqual([cacheName(NOW), "another"]);
  });

  it("is over where the browser refuses the claim", async () => {
    const { caches } = storage(cacheName(NOW));
    await expect(
      takeOver(caches, NOW, () => Promise.reject(new DOMException("no", "InvalidStateError"))),
    ).resolves.toBeUndefined();
  });
});
