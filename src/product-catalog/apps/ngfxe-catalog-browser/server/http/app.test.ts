// SPDX-License-Identifier: MPL-2.0
// The server over a copy of the test catalog, on a free port: every route, what it refuses, the headers on every
// answer, the pictures, and the reload event streams.
import { existsSync, readdirSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

import type { Carrier, CellColumn, DeepText, ProductDetail, CatalogIndex, Status } from "../../src/model/wire.ts";
import type { SearchResult } from "../../src/model/search.ts";
import { addPhotos, cleanup, copyOfFixture, edit, picturesOf, sharePhoto, tempDir } from "../../test/support.ts";
import { configOf } from "../config.ts";
import { type Running, start } from "../main.ts";

let running: Running;
let root: string;
let base: string;
const lines: string[] = [];

function startFixture(log: (line: string) => void): Promise<Running> {
  // port 0: the system picks a free port; a walk every 100 ms, so the test does not depend on notifications
  const config = configOf(
    ["--catalog", root, "--pictures", picturesOf(root), "--port", "0", "--no-watch", "--poll", "100"],
    {},
  );
  if (config === "help") throw new Error("help");
  return start({ ...config, dist: join(tempDir(), "no-dist") }, log);
}

beforeAll(async () => {
  root = copyOfFixture();
  // a drawn lead and back (300 x 600 WebPs)
  addPhotos(root, "dct4/a100-za1");
  sharePhoto(root, "dct4/a110-za2", "ZA-1");
  running = await startFixture((line) => lines.push(line));
  base = running.url.replace(/\/$/, "");
});

afterAll(async () => {
  await running.stop();
  cleanup();
});

const get = (path: string, init?: RequestInit) => fetch(base + path, init);
/** A WebP's pixel size, from its lossless (`VP8L`) header: the tests' pictures are written so (`test/webp.ts`). */
const webpSize = (b: Uint8Array): [number, number] | null => {
  const text = (from: number, to: number) => String.fromCharCode(...b.subarray(from, to));
  if (text(0, 4) !== "RIFF" || text(8, 12) !== "WEBP" || text(12, 16) !== "VP8L" || b[20] !== 0x2f) return null;
  const bits = new DataView(b.buffer, b.byteOffset).getUint32(21, true);
  return [(bits & 0x3fff) + 1, ((bits >>> 14) & 0x3fff) + 1];
};
const json = async <T>(path: string): Promise<T> => {
  const res = await get(path);
  expect(res.status, path).toBe(200);
  return (await res.json()) as T;
};

describe("the server's answers", () => {
  it("says what it read as it starts", () => {
    expect(lines.some((l) => l.includes("12 product types, 24 inventory items, 2 photos"))).toBe(true);
    expect(lines.some((l) => l.startsWith("listening on http://127.0.0.1:"))).toBe(true);
    expect(lines).toContain(`the pictures: ${picturesOf(root)}`);
    expect(lines).toContain("the folders are walked every 100 ms");
  });

  it("serves the reading: its state, the index, a product type, a cell's column, the text, an item's carriers", async () => {
    const status = await json<Status>("/api/status");
    expect(status).toMatchObject({ products: 12, items: 24, problems: 0, root });
    // the server's start in base 36, and the reading's number
    expect(status.reading).toMatch(/^[0-9a-z]+-1$/);

    const res = await get("/api/catalog");
    expect(res.headers.get("content-type")).toBe("application/json");
    expect(res.headers.get("content-encoding")).toBe("gzip");
    expect(res.headers.get("cache-control")).toBe("no-cache");
    const index = (await res.json()) as CatalogIndex;
    expect(index.products).toHaveLength(12);
    expect(index.items).toHaveLength(24);
    const za2 = index.products.find((p) => p.id === "ZA-2");
    expect(za2?.cells.photo).toBe("shared");
    expect(za2?.picture?.src).toBe("dct4/a100-za1/lead.webp");
    // an unchanged reading is not sent again
    const again = await get("/api/catalog", { headers: { "If-None-Match": res.headers.get("etag") ?? "" } });
    expect(again.status).toBe(304);
    // a client that takes no compression gets the plain text
    const plain = await get("/api/catalog", { headers: { "Accept-Encoding": "identity" } });
    expect(plain.headers.get("content-encoding")).toBeNull();
    expect(((await plain.json()) as CatalogIndex).reading).toBe(status.reading);

    const detail = await json<ProductDetail>("/api/products/ZA-1");
    expect(detail).toMatchObject({
      id: "ZA-1",
      folder: "dct4/a100-za1",
      photo_of: "ZA-1",
    });
    expect(detail).not.toHaveProperty("unfetched");
    expect(detail.files).toEqual(["builds.yaml", "facts.yaml"]);
    // the pictures' folder's, each with the version its address carries
    expect(detail.pictures).toEqual([
      { file: "dct4/a100-za1/back.webp", v: "abcdef012345", w: 300, h: 600 },
      { file: "dct4/a100-za1/lead.webp", v: "abcdef012345", w: 300, h: 600 },
    ]);
    expect((await get("/api/products/NOPE-1")).status).toBe(404);

    const column = await json<CellColumn>("/api/cells/parts.camera");
    expect(column["ZA-1"]?.[0]?.value).toBe("a CIF camera module behind an accelerator");
    expect((await get("/api/cells/summary.model")).status).toBe(404);

    const text = await json<DeepText>("/api/text");
    expect(text["ZA-1"]).toContain("a torch on a spare line");

    expect(await json<Carrier[]>("/api/hardware/fm-one/carriers")).toEqual([
      { id: "ZA-1", basis: "documents", from: ["parts.fm"] },
    ]);
    expect((await get("/api/hardware/nothing/carriers")).status).toBe(404);
    expect((await get("/api/nothing")).status).toBe(404);

    // the prose search, in the parts asked
    const found = await json<SearchResult>(`/api/search?w=${encodeURIComponent("~bar with")}`);
    expect(found.hits.map((h) => [h.id, h.cell, h.text])).toEqual([
      ["ZA-1", "about.design", "A plain bar with a four-way key."],
    ]);
    expect(found.hits[0]?.marks).toEqual([[8, 16]]);
    const facts = await json<SearchResult>(`/api/search?in=facts&w=${encodeURIComponent("~torch")}`);
    expect(facts.hits.map((h) => `${h.id} ${h.cell}`)).toEqual(["ZA-1 parts.unusual"]);
    const within = await json<SearchResult>(`/api/search?w=${encodeURIComponent("spec.market~americas")}`);
    expect(within.hits.map((h) => `${h.id} ${h.cell}`)).toEqual(["ZA-2 spec.market"]);
    // no words, or what is not a needle: nothing found
    expect(await json<SearchResult>("/api/search?w=nothing-here")).toEqual({ hits: [], total: 0, types: 0 });
    // the section whole, through `same_as`
    expect((await json<CellColumn>("/api/cells/about"))["ZA-2"]?.length).toBeGreaterThan(4);
  });

  it("names its reading on every JSON answer, and sends each body again only when it changed", async () => {
    const { reading } = await json<Status>("/api/status");
    const routes = [
      "/api/status",
      "/api/catalog",
      "/api/products/ZA-1",
      "/api/cells/parts.camera",
      "/api/text",
      "/api/hardware/fm-one/carriers",
      `/api/search?w=${encodeURIComponent("~bar with")}`,
      "/api/products/NOPE-1",
    ];
    for (const path of routes) {
      const res = await get(path);
      expect(res.headers.get("content-type"), path).toBe("application/json");
      expect(res.headers.get("catalog-reading"), path).toBe(reading);
      await res.arrayBuffer();
    }
    // each body has a tag per encoding, and a 304 for the tag the client holds
    for (const path of routes.slice(1, -1)) {
      for (const encoding of ["gzip", "identity"]) {
        const res = await get(path, { headers: { "Accept-Encoding": encoding } });
        const etag = res.headers.get("etag") ?? "";
        const gzipped = res.headers.get("content-encoding") === "gzip";
        expect(etag, `${path} ${encoding}`).toBe(gzipped ? `"${reading}-gz"` : `"${reading}"`);
        expect(res.headers.get("vary"), path).toBe("Accept-Encoding");
        expect(res.headers.get("cache-control"), path).toBe("no-cache");
        await res.arrayBuffer();
        const again = await get(path, { headers: { "Accept-Encoding": encoding, "If-None-Match": etag } });
        expect(again.status, `${path} ${encoding}`).toBe(304);
        expect(again.headers.get("catalog-reading"), path).toBe(reading);
      }
    }
    const zipped = await get("/api/catalog");
    const plain = await get("/api/catalog", { headers: { "Accept-Encoding": "identity" } });
    expect(zipped.headers.get("content-encoding")).toBe("gzip");
    expect(zipped.headers.get("etag")).not.toBe(plain.headers.get("etag"));
    await zipped.arrayBuffer();
    await plain.arrayBuffer();
    expect((await get("/api/status")).headers.get("cache-control")).toBe("no-store");
  });

  it("runs a search once a reading, however often it is asked", async () => {
    const search = vi.spyOn(running.catalog, "search");
    const path = `/api/search?in=facts&w=${encodeURIComponent("~stereo")}`;
    for (const encoding of ["gzip", "identity", "gzip"]) {
      const res = await get(path, { headers: { "Accept-Encoding": encoding } });
      expect(res.status).toBe(200);
      await res.arrayBuffer();
    }
    expect(search).toHaveBeenCalledTimes(1);
  });

  it("makes a product type's detail once a reading, and none for an unknown designator", async () => {
    const product = vi.spyOn(running.catalog, "product");
    let etag = "";
    for (const encoding of ["gzip", "identity", "gzip"]) {
      const res = await get("/api/products/ZA-3", { headers: { "Accept-Encoding": encoding } });
      expect(res.status).toBe(200);
      etag = res.headers.get("etag") ?? "";
      await res.arrayBuffer();
    }
    expect((await get("/api/products/ZA-3", { headers: { "If-None-Match": etag } })).status).toBe(304);
    expect((await get("/api/products/NOPE-1")).status).toBe(404);
    expect(product.mock.calls).toEqual([["ZA-3"]]);
  });

  it("sends its policy with every answer, and answers only what is addressed to this computer", async () => {
    for (const path of ["/api/status", "/photo/dct4/a100-za1/lead.webp", "/nowhere.png", "/"]) {
      const res = await get(path);
      const csp = res.headers.get("content-security-policy") ?? "";
      expect(csp, path).toContain("default-src 'self'");
      expect(csp, path).toContain("frame-ancestors 'none'");
      expect(res.headers.get("x-content-type-options"), path).toBe("nosniff");
      expect(res.headers.get("referrer-policy"), path).toBe("no-referrer");
      expect(res.headers.get("cross-origin-resource-policy"), path).toBe("same-origin");
      await res.arrayBuffer();
    }
    // Node's fetch cannot set Host, so these requests go through node:http
    const { request } = await import("node:http");
    const statusFor = (host: string) =>
      new Promise<number>((done, fail) => {
        const url = new URL(base);
        request({ host: url.hostname, port: url.port, path: "/api/status", headers: { Host: host } }, (res) => {
          res.resume();
          done(res.statusCode ?? 0);
        })
          .on("error", fail)
          .end();
      });
    expect(await statusFor("evil.example")).toBe(403);
    expect(await statusFor("evil.example:8460")).toBe(403);
    expect(await statusFor(`localhost:${new URL(base).port}`)).toBe(200);
    expect(await statusFor("[::1]:8460")).toBe(200);
  });

  it("only reads: no other method, no path out of the catalog, no file but the ones it shows", async () => {
    for (const method of ["POST", "PUT", "DELETE", "PATCH"]) {
      const res = await get("/api/status", { method });
      expect(res.status, method).toBe(405);
      expect(res.headers.get("allow")).toBe("GET, HEAD");
    }
    const head = await get("/api/status", { method: "HEAD" });
    expect(head.status).toBe(200);
    expect(await head.text()).toBe("");
    for (const path of [
      "/file/..%2f..%2fpackage.json",
      "/file/dct4/a100-za1/lead.webp",
      "/file/dct4/a100-za1/../../index.yaml/x",
      "/file/dct4/a100-za1/facts.yaml/extra",
      // a generation's folder shows its README and its families' pages, nothing else
      "/file/dct4/notes.md",
      "/file/dct4/family-.md",
      "/photo/dct4/a100-za1/facts.yaml",
      "/photo/dct4/a100-za1/lead-original.tif",
      // a JPEG no record names
      "/photo/dct4/a100-za1/lead.jpg",
      "/photo/dct4/a100-za1/photo.jpg",
      "/photo/dct4/a110-za2/lead.webp",
      "/photo/dct4/..%2fa100-za1/lead.webp",
      "/photo/dct4/a100-za1/photos/lead.webp",
      "/photo/dct4/a100-za1/other/lead.webp",
      "/api/products/..%2f..",
      // a name ending in a dot: on Windows `dct4.` is `dct4`
      "/photo/dct4./a100-za1/lead.webp",
      "/file/dct4./family-tiku.md",
      "/file/dct4/a100-za1./facts.yaml",
    ]) {
      expect((await get(path)).status, path).toBe(404);
    }
    // the URL parser folds these dots away, so this asks for the page's `/package.json`, not a catalog route
    const folded = await get("/file/%2e%2e/%2e%2e/package.json");
    expect(folded.status).not.toBe(200);
    // the not-built answer names the app's folder (no leak), but never holds the package file's JSON
    expect(await folded.text()).not.toContain('"name": "@ngfxe/catalog-browser"');
    for (const path of [
      "/file/index.yaml",
      "/file/SCHEMA.md",
      "/file/dct4/a100-za1/facts.yaml",
      "/file/dct4/a100-za1/builds.yaml",
      "/file/dct4/family-tiku.md",
    ]) {
      const res = await get(path);
      expect(res.status, path).toBe(200);
      expect(res.headers.get("content-type"), path).toBe("text/plain; charset=utf-8");
      expect((await res.text()).length, path).toBeGreaterThan(100);
    }
  });

  it("serves a picture as it is, by its type — every one a WebP in the pictures' folder —, and makes none", async () => {
    const photo = await get("/photo/dct4/a100-za1/lead.webp?v=abcdef012345");
    expect(photo.status).toBe(200);
    expect(photo.headers.get("content-type")).toBe("image/webp");
    expect(photo.headers.get("cache-control")).toBe("private, max-age=31536000, immutable");
    expect(webpSize(new Uint8Array(await photo.arrayBuffer()))).toEqual([300, 600]);
    // without a version: no-cache, and 304 when the browser's copy is current
    const plain = await get("/photo/dct4/a100-za1/lead.webp");
    expect(plain.headers.get("cache-control")).toBe("no-cache");
    await plain.arrayBuffer();
    expect(
      (
        await get("/photo/dct4/a100-za1/lead.webp", {
          headers: { "If-None-Match": plain.headers.get("etag") ?? "" },
        })
      ).status,
    ).toBe(304);
    // the second picture, served the same way; asked by a version its record does not give, it is not kept
    const back = await get("/photo/dct4/a100-za1/back.webp?v=1");
    expect(back.status).toBe(200);
    expect(back.headers.get("content-type")).toBe("image/webp");
    expect(back.headers.get("cache-control")).toBe("no-cache");
    expect(webpSize(new Uint8Array(await back.arrayBuffer()))).toEqual([300, 600]);
    // nothing is written: no thumbnail route, and no new file in the catalog or the pictures' folder
    const thumb = await get("/thumb/dct4/a100-za1/128.jpg?v=1");
    expect(thumb.status).not.toBe(200);
    expect(thumb.headers.get("content-type")).not.toBe("image/jpeg");
    await thumb.arrayBuffer();
    expect(readdirSync(join(root, "dct4/a100-za1"))).toEqual(["builds.yaml", "facts.yaml"]);
    expect(readdirSync(join(picturesOf(root), "dct4/a100-za1"))).toEqual(["back.webp", "lead.webp"]);
    expect(existsSync(join(root, "thumbs"))).toBe(false);
  });

  it("says the page is not built where it is not, and still serves the data", async () => {
    const res = await get("/products");
    expect(res.status).toBe(503);
    expect(await res.text()).toContain("npm start");
  });

  it("follows at most 64 event streams at once", async () => {
    const { request } = await import("node:http");
    const limited = await startFixture(() => undefined);
    const url = new URL(limited.url);
    /** Opens a stream on its own connection: its status, and the request to end it by. */
    const open = () =>
      new Promise<{ status: number; end: () => void }>((done, fail) => {
        const req = request({ host: url.hostname, port: url.port, path: "/api/events", agent: false }, (res) => {
          res.once("data", () => done({ status: res.statusCode ?? 0, end: () => req.destroy() }));
          if (res.statusCode !== 200) res.resume();
        }).on("error", fail);
        req.end();
      });
    try {
      const streams = await Promise.all(Array.from({ length: 64 }, open));
      expect(streams.every((s) => s.status === 200)).toBe(true);
      const more = await open();
      more.end();
      expect(more.status).toBe(503);
    } finally {
      await limited.stop();
    }
  });

  it("reads the catalog again when a file changes, and tells the open pages", async () => {
    const stream = await get("/api/events");
    expect(stream.headers.get("content-type")).toBe("text/event-stream");
    const reader = stream.body?.getReader() as ReadableStreamDefaultReader<Uint8Array> | undefined;
    if (reader === undefined) throw new Error("no stream");
    const decoder = new TextDecoder();
    let seen = "";
    const until = async (what: string) => {
      const end = Date.now() + 10_000;
      while (!seen.includes(what)) {
        if (Date.now() > end) throw new Error(`no \`${what}\` in the stream: ${seen}`);
        const { value, done } = await reader.read();
        if (done) break;
        seen += decoder.decode(value, { stream: true });
      }
    };
    await until("event: hello");
    const first = (await json<Status>("/api/status")).reading;
    expect(seen).toContain(`"reading":"${first}"`);

    edit(root, "dct4/a100-za1/facts.yaml", 'model: "A100"', 'model: "A100 Classic"');
    const later = new Date(Date.now() + 5000);
    utimesSync(join(root, "dct4/a100-za1/facts.yaml"), later, later);
    const second = first.replace(/-1$/, "-2");
    await until(`event: reload\ndata: {"reading":"${second}"}`);
    await reader.cancel();

    const index = await json<CatalogIndex>("/api/catalog");
    expect(index.reading).toBe(second);
    expect(index.products.find((p) => p.id === "ZA-1")?.model).toBe("A100 Classic");
    // the index is now stale, and a problem says so
    expect(index.problems.map((p) => p.kind)).toEqual(["stale-index"]);
    expect(lines.some((l) => l.startsWith(`read again (reading ${second})`))).toBe(true);
  });
});

describe("the built page", () => {
  it("is every page route's answer; any other path has it with a 404", async () => {
    const dist = tempDir();
    writeFileSync(join(dist, "index.html"), "<!doctype html><title>page</title>");
    const config = configOf(["--catalog", root, "--pictures", picturesOf(root), "--port", "0", "--no-watch"], {});
    if (config === "help") throw new Error("help");
    const page = await start({ ...config, dist }, () => undefined);
    try {
      for (const path of [
        "",
        "products",
        "products/ZA-1/family",
        "hardware/rf-alpha",
        "compare",
        "problems",
        "sources",
      ]) {
        const res = await fetch(page.url + path);
        expect(res.status, path).toBe(200);
        expect(await res.text(), path).toContain("<title>page</title>");
      }
      const missing = await fetch(`${page.url}nowhere`);
      expect(missing.status).toBe(404);
      expect(await missing.text()).toContain("<title>page</title>");
    } finally {
      await page.stop();
    }
  });

  it("serves its notices beside it as text", async () => {
    const dist = tempDir();
    writeFileSync(join(dist, "index.html"), "<!doctype html><title>page</title>");
    const files = ["THIRD-PARTY-NOTICES.txt", "LICENSE.txt", "NOTICE.txt"];
    for (const f of files) writeFileSync(join(dist, f), `${f}\n`);
    const config = configOf(["--catalog", root, "--pictures", picturesOf(root), "--port", "0", "--no-watch"], {});
    if (config === "help") throw new Error("help");
    const page = await start({ ...config, dist }, () => undefined);
    try {
      for (const f of files) {
        const res = await fetch(page.url + f);
        expect(res.status, f).toBe(200);
        expect(res.headers.get("content-type"), f).toBe("text/plain; charset=utf-8");
        expect(await res.text(), f).toBe(`${f}\n`);
      }
    } finally {
      await page.stop();
    }
  });
});
