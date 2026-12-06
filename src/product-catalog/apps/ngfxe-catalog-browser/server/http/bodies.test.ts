// SPDX-License-Identifier: MPL-2.0
// A reading's JSON bodies: each made once a reading, made ahead by `warm`, a reading's searches kept 32 at a time, and
// their tags new after a restart.
import type { IncomingMessage, ServerResponse } from "node:http";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";

import { afterAll, describe, expect, it, vi } from "vitest";

import { cleanup, copyOfFixture, edit, picturesOf, tempDir } from "../../test/support.ts";
import { configOf } from "../config.ts";
import { type Running, start } from "../main.ts";
import { Bodies } from "./bodies.ts";

afterAll(cleanup);

interface Sent {
  status: number;
  headers: Record<string, unknown>;
  body: Buffer | null;
}

/** One request through `bodies`, with fakes of Node's request and response. */
async function ask(
  bodies: Bodies,
  reading: string,
  key: string,
  make: () => unknown,
  headers: Record<string, string> = { "accept-encoding": "gzip" },
  search = false,
): Promise<Sent> {
  const sent: Sent = { status: 0, headers: {}, body: null };
  const req = { method: "GET", headers } as unknown as IncomingMessage;
  const res = {
    req,
    setHeader: (name: string, value: unknown) => (sent.headers[name.toLowerCase()] = value),
    writeHead: (status: number, more: Record<string, unknown> = {}) => {
      sent.status = status;
      for (const [k, v] of Object.entries(more)) sent.headers[k.toLowerCase()] = v;
    },
    end: (body?: Buffer) => (sent.body = body ?? null),
  } as unknown as ServerResponse;
  await bodies.json(req, res, reading, key, make, search);
  return sent;
}

/** A body big enough to be gzipped. */
const big = { words: "a catalog's index ".repeat(400) };

describe("a reading's bodies", () => {
  it("are made once a reading, and again for the next", async () => {
    const bodies = new Bodies();
    const make = vi.fn(() => big);
    const first = await ask(bodies, "r-1", "/api/catalog", make);
    expect(first.headers["content-encoding"]).toBe("gzip");
    expect(JSON.parse(gunzipSync(first.body ?? Buffer.alloc(0)).toString())).toEqual(big);
    await ask(bodies, "r-1", "/api/catalog", make, { "accept-encoding": "identity" });
    expect(make).toHaveBeenCalledTimes(1);
    await ask(bodies, "r-2", "/api/catalog", make);
    expect(make).toHaveBeenCalledTimes(2);
  });

  it("are made ahead, gzip and all, when warmed", async () => {
    const bodies = new Bodies();
    const make = vi.fn(() => big);
    await bodies.warm("r-1", "/api/catalog", make);
    const sent = await ask(bodies, "r-1", "/api/catalog", () => ({ made: "again" }));
    expect(make).toHaveBeenCalledTimes(1);
    expect(sent.headers.etag).toBe('"r-1-gz"');
    expect(JSON.parse(gunzipSync(sent.body ?? Buffer.alloc(0)).toString())).toEqual(big);
  });

  it("keep a reading's last 32 searches", async () => {
    const bodies = new Bodies();
    const made: string[] = [];
    const search = (n: number) =>
      ask(bodies, "r-1", `/api/search?w=${n}`, () => made.push(String(n)), { "accept-encoding": "gzip" }, true);
    for (let n = 0; n < 33; n++) await search(n);
    // the first was asked longest ago: dropped; the second, asked again, is kept over the third
    await search(1);
    await search(33);
    await search(0);
    await search(1);
    expect(made.slice(33)).toEqual(["33", "0"]);
  });
});

describe("a restart", () => {
  it("tags its bodies anew, even where an edit left the index the same length", async () => {
    const said: string[] = [];
    const copy = copyOfFixture();
    const serve = async () => {
      const config = configOf(["--catalog", copy, "--pictures", picturesOf(copy), "--port", "0", "--no-watch"], {});
      if (config === "help") throw new Error("help");
      return start({ ...config, dist: join(tempDir(), "no-dist") }, (line) => said.push(line));
    };
    const etagOf = async (run: Running) => {
      const res = await fetch(`${run.url}api/catalog`);
      await res.arrayBuffer();
      return res.headers.get("etag");
    };
    const one = await serve();
    const before = await etagOf(one);
    await one.stop();
    edit(copy, "dct4/a100-za1/facts.yaml", 'model: "A100"', 'model: "A101"');
    const two = await serve();
    try {
      expect(await etagOf(two)).not.toBe(before);
      expect(said.filter((l) => l.startsWith("12 product types"))).toHaveLength(2);
    } finally {
      await two.stop();
    }
  });
});
