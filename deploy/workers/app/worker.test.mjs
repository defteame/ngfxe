// SPDX-License-Identifier: MPL-2.0
//
// The app's Worker against its own test bucket (`node --test`; `cargo xtask deploy check` runs it and hands it the
// keys the publisher writes): the static files untouched, the store's files by key, the environment's pointer, ranges,
// conditions, refusals; and the installable page's files left to the static files, whose `_headers` (the app's render)
// give the service worker its `no-cache` and the manifest its type, which a Worker's own answer would lack.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { CLEAR_HEADER, CLEAR_PATH, covered, handle, keyOf } from "./worker.mjs";

const SHA = "a".repeat(64);
const MEMBER = `files/${SHA}.nor.gz`;

/** An R2 object of `bytes` as the binding answers it (a range, a precondition). */
function object(key, bytes, meta, opts = {}) {
  const etag = `"${key.length}-${bytes.length}"`;
  const o = {
    key,
    size: bytes.length,
    httpEtag: etag,
    writeHttpMetadata: (h) => {
      h.set("content-type", meta.type);
      h.set("cache-control", meta.cache);
    },
  };
  const cond = opts.onlyIf;
  if (cond?.get?.("if-none-match") === etag) return o; // no body: the precondition not met
  const range = cond?.get?.("range");
  if (range) {
    const m = /^bytes=(\d*)-(\d*)$/.exec(range);
    let r;
    if (m[1] === "") r = { suffix: Number(m[2]) };
    else if (m[2] === "") r = { offset: Number(m[1]) };
    else r = { offset: Number(m[1]), length: Number(m[2]) - Number(m[1]) + 1 };
    const c = covered(r, bytes.length);
    return { ...o, range: r, body: new Blob([bytes.slice(c.offset, c.offset + c.length)]).stream() };
  }
  return { ...o, body: new Blob([bytes]).stream() };
}

function env(manifest) {
  const store = new Map([
    [
      MEMBER,
      [
        new Uint8Array([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]),
        { type: "application/gzip", cache: "public, max-age=31536000, immutable" },
      ],
    ],
    ["manifest.json", [new TextEncoder().encode('{"env":"prod"}'), { type: "application/json", cache: "no-cache" }]],
    ["manifest-dev.json", [new TextEncoder().encode('{"env":"dev"}'), { type: "application/json", cache: "no-cache" }]],
  ]);
  const asked = [];
  return {
    asked,
    MANIFEST: manifest,
    ASSETS: { fetch: async (req) => new Response(`asset ${new URL(req.url).pathname}`) },
    FILES: {
      get: async (key, opts) => {
        asked.push(key);
        const e = store.get(key);
        return e ? object(key, e[0], e[1], opts) : null;
      },
      head: async (key) => {
        asked.push(key);
        const e = store.get(key);
        return e ? object(key, e[0], e[1]) : null;
      },
    },
  };
}

const get = (path, headers = {}, method = "GET") => new Request(`https://app.example.com${path}`, { method, headers });

test("a path names a key of the store, or the static files answer", () => {
  assert.equal(keyOf("/index.html", "manifest.json"), null);
  assert.equal(keyOf("/images/manifest.json", "manifest-dev.json"), "manifest-dev.json");
  assert.equal(keyOf("/images/registry.json", "manifest-dev.json"), "registry-dev.json");
  assert.equal(keyOf("/images/registry.json", "manifest.json"), "registry.json");
  assert.equal(keyOf("/images/registry.json.sig", "manifest.json"), "registry.json.sig");
  assert.equal(keyOf("/images/registry-dev.json", "manifest.json"), "");
  assert.equal(keyOf(`/images/${MEMBER}`, "manifest.json"), MEMBER);
  assert.equal(keyOf(`/images/files/${SHA}.stamp.json`, "x"), `files/${SHA}.stamp.json`);
  assert.equal(keyOf(`/images/offer-${SHA}.json`, "x"), `offer-${SHA}.json`);
  assert.equal(keyOf(`/images/catalogue-${SHA}.json`, "x"), `catalogue-${SHA}.json`);
  for (const bad of [
    "/images/",
    "/images/index/x.json",
    "/images/inputs/abc",
    "/images/files/abc.nor.gz",
    "/images/offer-abc.json",
    `/images/shelf-${SHA}.json`,
    "/images/../x",
  ]) {
    assert.equal(keyOf(bad, "manifest.json"), "", bad);
  }
});

// the files' bucket's keys as the Rust that writes them names them, each with the path the app asks it by and the
// environment's pointer: `cargo xtask deploy check` hands them over
const STORE_KEYS = process.env.NGFXE_STORE_KEYS;

test(
  "each key the publisher writes is the one its path reads",
  { skip: STORE_KEYS ? false : "NGFXE_STORE_KEYS is unset: `cargo xtask deploy check` sets it" },
  () => {
    const cases = JSON.parse(STORE_KEYS);
    assert.ok(cases.length > 0, "no keys handed over");
    for (const [path, manifest, key] of cases) {
      assert.equal(keyOf(path, manifest), key, `${path} (MANIFEST ${manifest})`);
    }
  },
);

test("the static files are the static files' own answer", async () => {
  const e = env("manifest.json");
  const r = await handle(get("/studio/index.html"), e);
  assert.equal(await r.text(), "asset /studio/index.html");
  assert.deepEqual(e.asked, [], "the bucket never asked");
});

test("the environment's pointer and the store's files, with their own headers", async () => {
  const dev = env("manifest-dev.json");
  const p = await handle(get("/images/manifest.json"), dev);
  assert.equal(p.status, 200);
  assert.equal(await p.text(), '{"env":"dev"}');
  assert.equal(p.headers.get("cache-control"), "no-cache");
  const m = await handle(get(`/images/${MEMBER}`), dev);
  assert.equal(m.status, 200);
  assert.equal(m.headers.get("content-type"), "application/gzip");
  assert.equal(m.headers.get("content-encoding"), null, "never a Content-Encoding on a member");
  assert.equal(m.headers.get("cross-origin-resource-policy"), "same-origin");
  assert.equal(m.headers.get("x-content-type-options"), "nosniff");
  assert.equal((await m.arrayBuffer()).byteLength, 10);
  const prod = env(undefined);
  assert.equal(await (await handle(get("/images/manifest.json"), prod)).text(), '{"env":"prod"}', "prod's by default");
});

test("a range comes back 206 with its Content-Range", async () => {
  const e = env("manifest.json");
  const r = await handle(get(`/images/${MEMBER}`, { range: "bytes=4-" }), e);
  assert.equal(r.status, 206);
  assert.equal(r.headers.get("content-range"), "bytes 4-9/10");
  assert.deepEqual([...new Uint8Array(await r.arrayBuffer())], [4, 5, 6, 7, 8, 9]);
  const mid = await handle(get(`/images/${MEMBER}`, { range: "bytes=2-3" }), e);
  assert.equal(mid.headers.get("content-range"), "bytes 2-3/10");
  const tail = await handle(get(`/images/${MEMBER}`, { range: "bytes=-3" }), e);
  assert.equal(tail.headers.get("content-range"), "bytes 7-9/10");
});

test("a condition met is 304, HEAD has the length, the rest is refused", async () => {
  const e = env("manifest.json");
  const first = await handle(get(`/images/${MEMBER}`), e);
  const etag = first.headers.get("etag");
  const again = await handle(get(`/images/${MEMBER}`, { "if-none-match": etag }), e);
  assert.equal(again.status, 304);
  const head = await handle(get(`/images/${MEMBER}`, {}, "HEAD"), e);
  assert.equal(head.status, 200);
  assert.equal(head.headers.get("content-length"), "10");
  assert.equal((await handle(get(`/images/files/${"b".repeat(64)}.nor.gz`), e)).status, 404, "not in the bucket");
  assert.equal((await handle(get("/images/inputs/x"), e)).status, 404, "not a key of the store");
  const put = await handle(get(`/images/${MEMBER}`, {}, "PUT"), e);
  assert.equal(put.status, 405);
  assert.equal(put.headers.get("allow"), "GET, HEAD");
});

test("the installable page's files are the static files', under the site's _headers", async () => {
  for (const path of ["/sw.js", "/manifest.webmanifest", "/icon-192.png", "/icon-maskable-512.png", "/pass/"]) {
    assert.equal(keyOf(path, "manifest.json"), null, path);
    const e = env("manifest.json");
    const r = await handle(get(path), e);
    assert.equal(await r.text(), `asset ${path}`, path);
    assert.deepEqual(e.asked, [], "the bucket never asked");
  }
  // the Worker runs first for the images and *Clear all data*'s path alone: Cloudflare applies `_headers` to the static
  // files' answers, never to a Worker's own
  const config = JSON.parse(
    readFileSync(new URL("./wrangler.jsonc", import.meta.url), "utf8")
      .split("\n")
      .filter((l) => !l.trimStart().startsWith("//"))
      .join("\n"),
  );
  assert.deepEqual(config.assets.run_worker_first, ["/images/*", CLEAR_PATH]);
});

test("the site's storage is cleared for the app's own request alone", async () => {
  const ask = (method, headers) => handle(get(CLEAR_PATH, headers, method), env("manifest.json"));
  const ok = await ask("POST", { [CLEAR_HEADER]: "storage", "sec-fetch-site": "same-origin" });
  assert.equal(ok.status, 204);
  assert.equal(ok.headers.get("clear-site-data"), '"storage"');
  assert.equal(ok.headers.get("cache-control"), "no-store");
  // a browser that does not say where a request comes from: the app's header suffices
  assert.equal((await ask("POST", { [CLEAR_HEADER]: "storage" })).status, 204);
  // a link (a GET), a form or another site's page (no header of the app's, or another site's), never
  for (const [method, headers] of [
    ["GET", { [CLEAR_HEADER]: "storage" }],
    ["POST", {}],
    ["POST", { "sec-fetch-site": "same-origin" }],
    ["POST", { [CLEAR_HEADER]: "storage", "sec-fetch-site": "cross-site" }],
    ["POST", { [CLEAR_HEADER]: "storage", "sec-fetch-site": "same-site" }],
  ]) {
    const r = await ask(method, headers);
    assert.notEqual(r.status, 204, `${method} ${JSON.stringify(headers)}`);
    assert.equal(r.headers.get("clear-site-data"), null, `${method} ${JSON.stringify(headers)}`);
  }
});
