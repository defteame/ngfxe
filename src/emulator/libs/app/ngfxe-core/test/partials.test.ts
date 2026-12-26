// SPDX-License-Identifier: MPL-2.0
// A download's partial file in the origin-private file system (../src/images/partials.ts), on the OPFS stand-in
// (./opfs.ts), which keeps the usage Chrome keeps for the origin: a part removed is emptied through its handle first,
// so the kept usage never drops below zero (Chrome reads that back after a restart as nearly 4 GiB).

import { describe, expect, it } from "vitest";

import { partials } from "../src/images/partials.ts";
import { clearOpfs, installOpfs, opfsFiles } from "./opfs.ts";

const PART = "dies/.partial/x.nor.gz.part";

describe("partial files", () => {
  it("a part removed leaves the kept usage where it was", async () => {
    const tally = installOpfs();
    const store = await partials();
    expect(store.kind).toBe("OPFS");
    const f = await store.open(PART);
    f.write(0, new Uint8Array(1 << 20).fill(7));
    await f.close();
    expect(opfsFiles().get(`ngfxe/${PART}`)?.length).toBe(1 << 20);
    await store.remove(PART);
    expect(opfsFiles().has(`ngfxe/${PART}`)).toBe(false);
    expect(tally.saved).toBe(0);
  });

  it("a part held open is left whole", async () => {
    const tally = installOpfs();
    const store = await partials();
    const f = await store.open(PART);
    f.write(0, new Uint8Array(1000).fill(1));
    await store.remove(PART);
    expect(opfsFiles().get(`ngfxe/${PART}`)?.length).toBe(1000);
    await f.close();
    expect(tally.saved).toBe(0);
  });

  it("a part the browser deleted is not closed", async () => {
    const tally = installOpfs();
    const store = await partials();
    const f = await store.open(PART);
    f.write(0, new Uint8Array(1000).fill(1));
    clearOpfs();
    await f.close();
    expect(tally.stuck).toEqual([]);
  });

  it("tabs that start at once all keep their parts, and leave no scratch file", async () => {
    const tally = installOpfs();
    const stores = await Promise.all([partials(), partials(), partials()]);
    expect(stores.map((s) => s.kind)).toEqual(["OPFS", "OPFS", "OPFS"]);
    expect([...opfsFiles().keys()]).toEqual([]);
    expect(tally.refused).toEqual([]);
  });

  it("where no handle opens, parts are kept in memory and no scratch file stays", async () => {
    installOpfs(new Map(), { unreadable: (_, lookup) => !lookup });
    expect((await partials()).kind).toBe("memory");
    expect([...opfsFiles().keys()]).toEqual([]);
  });

  it("a part already gone is no error", async () => {
    const tally = installOpfs();
    const store = await partials();
    await store.remove("dies/.partial/none.part");
    expect(tally.saved).toBe(0);
  });
});
