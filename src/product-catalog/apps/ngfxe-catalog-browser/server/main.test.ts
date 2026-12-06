// SPDX-License-Identifier: MPL-2.0
// The server as Node runs it, its types stripped: `--check` over the test catalog loads every module it imports. And a
// new reading that cannot be published: said, and the server serves on.
import { spawnSync } from "node:child_process";
import { utimesSync } from "node:fs";
import { join } from "node:path";

import { afterAll, describe, expect, it, vi } from "vitest";

import { FIXTURE, cleanup, copyOfFixture, edit, picturesOf, tempDir } from "../test/support.ts";
import { configOf } from "./config.ts";
import { Bodies } from "./http/bodies.ts";
import { start } from "./main.ts";

afterAll(cleanup);

describe("node server/main.ts --check", () => {
  it("reads the test catalog and says what it found", () => {
    const run = spawnSync(
      process.execPath,
      [join(import.meta.dirname, "main.ts"), "--check", "--catalog", FIXTURE, "--pictures", picturesOf(FIXTURE)],
      { encoding: "utf8" },
    );
    expect(run.status).toBe(0);
    expect(run.stdout).toMatch(
      /^12 product types, 24 inventory items, \d+ photos, read in \d+ ms; 0 files unreadable, \d+ warnings$/m,
    );
  });
});

describe("a new reading", () => {
  it("that cannot be published is said, and the server serves on", async () => {
    const root = copyOfFixture();
    const config = configOf(
      ["--catalog", root, "--pictures", picturesOf(root), "--port", "0", "--no-watch", "--poll", "50"],
      {},
    );
    if (config === "help") throw new Error("help");
    const lines: string[] = [];
    const run = await start({ ...config, dist: join(tempDir(), "no-dist") }, (line) => lines.push(line));
    const warm = vi.spyOn(Bodies.prototype, "warm").mockRejectedValueOnce(new Error("out of memory"));
    try {
      edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', 'model: "A101"');
      const later = new Date(Date.now() + 5000);
      utimesSync(join(root, "dct4/a100-za1/facts.yaml"), later, later);
      const said = (l: string) => l.endsWith("-2 (out of memory)") && l.startsWith("the open pages were not told");
      await vi.waitFor(() => expect(lines.some(said)).toBe(true), { timeout: 10_000 });
      const res = await fetch(`${run.url}api/catalog`);
      expect(res.status).toBe(200);
      expect(res.headers.get("catalog-reading")).toMatch(/-2$/);
      await res.arrayBuffer();
    } finally {
      warm.mockRestore();
      await run.stop();
    }
  });
});
