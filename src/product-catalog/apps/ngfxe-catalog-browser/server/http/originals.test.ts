// SPDX-License-Identifier: MPL-2.0
// The originals held outside the repository: served only from their folder, and only as their record describes them.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterAll, beforeAll, describe, expect, it } from "vitest";

import type { ProductDetail } from "../../src/model/wire.ts";
import { HELD_ORIGINAL, addHeldOriginals, cleanup, copyOfFixture, picturesOf, tempDir } from "../../test/support.ts";
import { configOf } from "../config.ts";
import { type Running, start } from "../main.ts";

afterAll(cleanup);

describe("the originals held outside the repository", () => {
  /** Starts a server, with the `extra` arguments, over a catalog copy whose ZA-1 records three held originals, two of
   *  them in `held`. */
  async function serve(
    extra: string[],
    held = originals,
  ): Promise<{ at: (path: string, init?: RequestInit) => Promise<Response>; run: Running; stop: () => Promise<void> }> {
    const copy = copyOfFixture();
    addHeldOriginals(copy, "dct4/a100-za1", held);
    const config = configOf(
      ["--catalog", copy, "--pictures", picturesOf(copy), "--port", "0", "--no-watch", ...extra],
      {},
    );
    if (config === "help") throw new Error("help");
    const run = await start({ ...config, dist: join(tempDir(), "no-dist") }, (line) => said.push(line));
    const at = run.url.replace(/\/$/, "");
    return { at: (path, init) => fetch(at + path, init), run, stop: () => run.stop() };
  }
  let originals: string;
  /** The servers' start-up log lines. */
  const said: string[] = [];

  beforeAll(() => {
    originals = tempDir();
  });

  it("serves none without the originals folder, and says how to", async () => {
    const s = await serve([]);
    try {
      expect(said).toContain("the originals held outside the repository: none served (--originals names their folder)");
      const detail = (await (await s.at("/api/products/ZA-1")).json()) as ProductDetail;
      expect(detail.originals).toBeNull();
      const res = await s.at("/original/dct4/a100-za1/back-original.tif");
      expect(res.status).toBe(404);
      expect(((await res.json()) as { error: string }).error).toContain("--originals");
    } finally {
      await s.stop();
    }
  });

  it("with it, serves a held original its record describes, and nothing else", async () => {
    const s = await serve(["--originals", originals]);
    try {
      const detail = (await (await s.at("/api/products/ZA-1")).json()) as ProductDetail;
      // the held originals in the folder (not the left one)
      expect(detail.originals).toEqual(["back-original.tif", "right-original.tif"]);
      const res = await s.at("/original/dct4/a100-za1/back-original.tif");
      expect(res.status).toBe(200);
      expect(res.headers.get("content-type")).toBe("image/tiff");
      expect(res.headers.get("content-disposition")).toBe('inline; filename="back-original.tif"');
      expect(res.headers.get("cross-origin-resource-policy")).toBe("same-origin");
      expect(new Uint8Array(await res.arrayBuffer())).toEqual(HELD_ORIGINAL);
      // again, its digest already verified
      expect((await s.at("/original/dct4/a100-za1/back-original.tif", { method: "HEAD" })).status).toBe(200);
      // a file that is not the recorded original: refused with the reason
      const other = await s.at("/original/dct4/a100-za1/right-original.tif");
      expect(other.status).toBe(409);
      expect(((await other.json()) as { error: string }).error).toContain("not the recorded original");
      for (const path of [
        // not in the folder
        "/original/dct4/a100-za1/left-original.tif",
        // the lead's original is recorded too, but not in the folder
        "/original/dct4/a100-za1/lead-original.tif",
        // a wrong extension, another type's folder, a path out of the folder, an extra segment
        "/original/dct4/a100-za1/back-original.jpg",
        "/original/dct4/a200-za3/back-original.tif",
        "/original/dct4/..%2fa100-za1/back-original.tif",
        "/original/dct4/a100-za1/x/back-original.tif",
        "/original/dct4/a100-za1",
      ]) {
        expect((await s.at(path)).status, path).toBe(404);
      }
      expect((await s.at("/original/dct4/a100-za1/back-original.tif", { method: "POST" })).status).toBe(405);
    } finally {
      await s.stop();
    }
  });

  it("lists an original put in the folder from the next reading", async () => {
    const held = tempDir();
    const s = await serve(["--originals", held], held);
    try {
      const before = await s.at("/api/products/ZA-1");
      expect(((await before.json()) as ProductDetail).originals).toEqual(["back-original.tif", "right-original.tif"]);
      writeFileSync(join(held, "dct4/a100-za1/left-original.tif"), HELD_ORIGINAL);
      expect(await s.run.catalog.refresh()).not.toBe("unchanged");
      const after = await s.at("/api/products/ZA-1", {
        headers: { "If-None-Match": before.headers.get("etag") ?? "" },
      });
      expect(after.status).toBe(200);
      expect(((await after.json()) as ProductDetail).originals).toEqual([
        "back-original.tif",
        "left-original.tif",
        "right-original.tif",
      ]);
    } finally {
      await s.stop();
    }
  });
});
