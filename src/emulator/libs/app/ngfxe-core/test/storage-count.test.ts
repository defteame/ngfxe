// SPDX-License-Identifier: MPL-2.0
// The browser's count of the origin's file system put right as the core's worker starts (../src/storage-count.ts), on
// the OPFS stand-in (./opfs.ts), which keeps that count as Chrome does: one an earlier core took below zero (read back
// as nearly 4 GiB) is mended without removing anything; one that holds is left alone.

import { describe, expect, it } from "vitest";

import { MENDED_FILE, REPAIR_FILE, mendCount, missing } from "../src/storage-count.ts";
import { installOpfs, opfsFiles } from "./opfs.ts";

const MB = 1024 * 1024;

describe("the count mended", () => {
  it("takes nothing where it holds, or where the files there are as many", () => {
    expect(missing(40 * MB, 40 * MB, MB)).toBeNull();
    expect(missing(3_500_000_000, 3_490_000_000, 0)).toBeNull();
    // a browser's as reported: 4,078.5 MB counted with 9.4 MB there, a megabyte of it the sounds'
    expect(missing(4_078_500_000, 9_400_000, 1_000_000)).toBe(2 ** 32 - 4_078_500_000 + 1_000_000 + MB);
  });

  it("puts a count below zero right, removing nothing of the person's", async () => {
    const die = new Uint8Array(16 * MB).fill(3);
    const tally = installOpfs(new Map([["ngfxe/phones/mine/media/upp.nor", die]]));
    // an earlier core removed a 16 MiB file written through a handle, whole
    tally.saved = -16 * MB;
    const added = await mendCount();
    expect(added).toBe(16 * MB + MB);
    expect(tally.saved).toBe(MB);
    expect(opfsFiles().has(REPAIR_FILE)).toBe(false);
    expect(opfsFiles().get("ngfxe/phones/mine/media/upp.nor")?.length).toBe(16 * MB);
    expect(opfsFiles().has(MENDED_FILE)).toBe(true);
    // a page loaded again before the browser restarts reads the old count still (Chrome shows the mended one after
    // its restart): nothing more is added
    const nav = globalThis.navigator as unknown as { storage: { estimate: () => Promise<unknown> } };
    const after = nav.storage.estimate;
    nav.storage.estimate = () =>
      Promise.resolve({ usage: 2 ** 32 - 16 * MB, quota: 2 ** 34, usageDetails: { fileSystem: 2 ** 32 - 16 * MB } });
    expect(await mendCount()).toBe(0);
    expect(tally.saved).toBe(MB);
    // after the restart the count holds: nothing to do, the mark gone
    nav.storage.estimate = after;
    expect(await mendCount()).toBe(0);
    expect(tally.saved).toBe(MB);
    expect(opfsFiles().has(MENDED_FILE)).toBe(false);
  });

  it("leaves a count that holds", async () => {
    const tally = installOpfs(new Map([["ngfxe/config/gui.toml", new Uint8Array(100)]]));
    expect(await mendCount()).toBe(0);
    expect(tally.saved).toBe(0);
  });
});
