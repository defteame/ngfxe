// SPDX-License-Identifier: MPL-2.0
// A new reading published: its index made and gzipped before the open pages are told, and nothing told of a reading a
// newer one took over.
import { utimesSync } from "node:fs";
import { join } from "node:path";

import { afterAll, afterEach, describe, expect, it, vi } from "vitest";

import type { Reload } from "../../src/model/wire.ts";
import { catalogOf, cleanup, copyOfFixture, edit, picturesOf } from "../../test/support.ts";
import { configOf } from "../config.ts";
import { createApp } from "./app.ts";
import { Bodies } from "./bodies.ts";
import { Events } from "./events.ts";

afterAll(cleanup);
afterEach(() => {
  vi.restoreAllMocks();
});

describe("a reading published", () => {
  it("is warmed before the pages are told of it, and a reading a newer one took over is not told", async () => {
    const root = copyOfFixture();
    const catalog = await catalogOf(root);
    const config = configOf(["--catalog", root, "--pictures", picturesOf(root), "--no-watch"], {});
    if (config === "help") throw new Error("help");
    const app = createApp(config, catalog);
    const order: string[] = [];
    // a warm that takes a while
    vi.spyOn(Bodies.prototype, "warm").mockImplementation(async (reading) => {
      order.push(`warm ${reading}`);
      await new Promise((done) => setTimeout(done, 20));
      order.push("warmed");
    });
    vi.spyOn(Events.prototype, "announce").mockImplementation((data) => {
      order.push(`announce ${(data as Reload).reading}`);
    });
    try {
      const first = catalog.current;
      const id = first.index.reading;
      await app.publish(first);
      expect(order).toEqual([`warm ${id}`, "warmed", `announce ${id}`]);

      edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', 'model: "A101"');
      const later = new Date(Date.now() + 5000);
      utimesSync(join(root, "dct4/a100-za1/facts.yaml"), later, later);
      expect(await catalog.refresh()).not.toBe("unchanged");
      order.length = 0;
      await app.publish(first);
      expect(order).toEqual([`warm ${id}`, "warmed"]);
    } finally {
      await app.close();
    }
  });
});
