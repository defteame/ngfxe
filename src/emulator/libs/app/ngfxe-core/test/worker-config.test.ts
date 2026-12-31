// SPDX-License-Identifier: MPL-2.0
// The core's worker's settings in its name (src/worker/config.ts): the names the client writes for each of its options
// — the LLE worker's makers, the built-in sounds' folder — and what the worker reads back of them.

import { afterEach, describe, expect, it } from "vitest";

import { sayAlone, type WorkerConfig, workerConfig, workerName } from "../src/worker/config.ts";

const plain: WorkerConfig = { maker: { on: true, rounds: false, ring: true }, second: true, sounds: null };
const sounds = "https://example.test/app/sounds/";

describe("the core's worker's name", () => {
  it("is written as each option says", () => {
    expect(workerName(false, plain)).toBe("ngfxe-core");
    expect(workerName(true, plain)).toBe("ngfxe-core-lle");
    expect(workerName(false, { ...plain, maker: { ...plain.maker, on: false }, sounds })).toBe(
      `ngfxe-core sounds=${encodeURIComponent(sounds)}`,
    );
    expect(workerName(true, { maker: { on: false, rounds: false, ring: true }, second: true, sounds: null })).toBe(
      "ngfxe-core-lle nomaker",
    );
    expect(workerName(true, { maker: { on: true, rounds: true, makers: 3, ring: false }, second: true, sounds })).toBe(
      `ngfxe-core-lle rounds makers=3 noring sounds=${encodeURIComponent(sounds)}`,
    );
    expect(
      workerName(true, { maker: { on: true, rounds: false, warmAhead: 0, ring: true }, second: true, sounds: null }),
    ).toBe("ngfxe-core-lle warm0");
    expect(workerName(true, { ...plain, second: false, sounds })).toBe(
      `ngfxe-core-lle nosecond sounds=${encodeURIComponent(sounds)}`,
    );
  });

  it("is read back as it was written; a word the worker does not know, or a value out of its range, is none", () => {
    const configs: WorkerConfig[] = [
      plain,
      { ...plain, second: false },
      { ...plain, second: "modem" },
      { ...plain, second: "engine" },
      { ...plain, threads: 2 },
      { ...plain, threads: 3, sounds },
      { ...plain, second: false, why: "browser" },
      { ...plain, second: false, why: "few" },
      { ...plain, second: false, why: "lost" },
      { maker: { on: false, rounds: false, ring: true }, second: true, sounds },
      { maker: { on: true, rounds: true, makers: 8, ring: false }, second: true, sounds: null },
      { maker: { on: true, rounds: false, warmAhead: 0, makers: 1, ring: true }, second: true, sounds },
    ];
    for (const c of configs) expect(workerConfig(workerName(true, c))).toEqual(c);
    expect(workerConfig(undefined)).toEqual(plain);
    expect(workerConfig("ngfxe-core-lle makers=9 makers=x shiny threads=1 threads=4 why=me")).toEqual(plain);
    expect(workerConfig("ngfxe-core sounds=not%20a%20url").sounds).toBeNull();
  });
});

describe("a worker that may have no second one", () => {
  const scope = globalThis as unknown as { ngfxeThreads?: () => unknown };
  const said = (): unknown => scope.ngfxeThreads?.();
  afterEach(() => {
    delete scope.ngfxeThreads;
  });

  it("says why, unless its second workers say it", () => {
    sayAlone(plain);
    expect(said()).toBeUndefined();
    sayAlone({ ...plain, second: false });
    expect(said()).toEqual({ beside: 0, why: "off" });
    // what is there stays
    sayAlone({ ...plain, second: false, why: "lost" });
    expect(said()).toEqual({ beside: 0, why: "off" });
    delete scope.ngfxeThreads;
    sayAlone({ ...plain, second: false, why: "browser" });
    expect(said()).toEqual({ beside: 0, why: "browser" });
  });
});
