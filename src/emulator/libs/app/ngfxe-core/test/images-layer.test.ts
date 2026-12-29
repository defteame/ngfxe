// SPDX-License-Identifier: MPL-2.0
// The pre-built images layer in the core's worker, against a fake core (it answers `hello`, `hash` and `import` as the
// web core does: in order, a report per import) and a fake registry (ranges, a transfer cut short, a server that
// ignores `Range` or hides `Content-Range`, a changed file): the offer, a download checked and installed through
// `import`, its resumes, its refusals, a cancel, and the page's own `hash` passed through untouched.

import { createHash } from "node:crypto";
import { gzipSync } from "node:zlib";

import { beforeEach, describe, expect, it } from "vitest";

import type { ImageOffer, Event } from "../src/generated/protocol.ts";
import { PROTOCOL } from "../src/generated/protocol.ts";
import { startWithImages } from "../src/images/layer.ts";
import { memoryPartials, type Partials } from "../src/images/partials.ts";

const sha = (b: Uint8Array): string => createHash("sha256").update(b).digest("hex");
const BASE = "https://images.example/pub/";
const BUILD = "ab12-0100";
const ID = `${BUILD}-r3-m2`;
const DIE_KEY = `dies/${BUILD}/r3/final.nor`;
const STAMP_KEY = `dies/${BUILD}/r3/stamp.json`;
const PART = `dies/.partial/${ID}.nor.gz.part`;

/** A die of a MiB that gzip cannot shrink much (a member of several 256 KiB steps). */
function die(): Uint8Array {
  const b = new Uint8Array(1 << 20);
  let x = 12345;
  for (let i = 0; i < b.length; i++) {
    x = (Math.imul(x, 1103515245) + 12345) >>> 0;
    b[i] = i % 4096 < 1024 ? 0xff : x >>> 24;
  }
  return b;
}

interface Published {
  die: Uint8Array;
  member: Uint8Array;
  stamp: Uint8Array;
  files: Map<string, Uint8Array>;
}

function publish(): Published {
  const d = die();
  const member = new Uint8Array(gzipSync(d, { level: 9 }));
  const stamp = new TextEncoder().encode(
    JSON.stringify({
      schema: "ngfxe.factory.stamp/1",
      build: BUILD,
      key: { factory: 3, machine: 2 },
      die: { image: { size: d.length, sha256: sha(d) } },
    }),
  );
  const manifest = {
    schema: "ngfxe.images/1",
    made: "2026-09-26T00:00:00Z",
    producer: { name: "ngfxe", version: "0.1.0" },
    images: [
      {
        id: ID,
        build: BUILD,
        product: "AB-12",
        model: "Test Phone",
        firmware: "01.00",
        board: "ab12-0100",
        hwid: "0100",
        factory: 3,
        machine_behaviour: 2,
        made: "2026-09-26T00:00:00Z",
        image: { size: d.length, sha256: sha(d) },
        file: { url: `${ID}.nor.gz`, encoding: "gzip", size: member.length, sha256: sha(member) },
        stamp: { url: `${ID}.stamp.json`, size: stamp.length, sha256: sha(stamp) },
      },
    ],
  };
  const files = new Map<string, Uint8Array>([
    [`${BASE}manifest.json`, new TextEncoder().encode(JSON.stringify(manifest))],
    [`${BASE}${ID}.nor.gz`, member],
    [`${BASE}${ID}.stamp.json`, stamp],
  ]);
  return { die: d, member, stamp, files };
}

/** How the fake server misbehaves. */
interface Quirks {
  /** Answers with the whole file whatever the `Range`. */
  noRanges?: boolean;
  /** Leaves `Content-Range` out of a `206` (another origin that does not expose it). */
  hideRange?: boolean;
  /** Says the wrong start in `Content-Range`. */
  wrongStart?: boolean;
  /** Cuts the member's transfer after this many bytes, this many times. */
  cut?: { at: number; times: number };
  /** Sends the member to a store on another origin that does not let the page read it: the fetch fails as a browser's
   *  does, a `HEAD` that does not follow redirects sees the `302`. */
  storeRefuses?: boolean;
  /** Every fetch fails as a browser's does when a server on another origin sends no CORS headers. */
  noCors?: boolean;
  /** The answers for the file whose name ends so stop coming after this many bytes (the connection still open, as a
   *  browser that never hands the body's last part to the reader leaves it), this many times; an abort ends them. */
  stall?: { file: string; at: number; times: number };
  /** The layer's stall time, ms (a test's, short). */
  stallMs?: number;
  /** The core keeps a die's other media (a family's module). */
  media?: boolean;
  /** The member's every fetch fails as a browser's does when the network gives up ("Failed to fetch"). */
  memberFails?: boolean;
  /** A `HEAD` (the layer's probe after a failure) gets no answer: only an abort ends it. */
  probeHangs?: boolean;
  /** The core's storage, where the layer's partial files are in it too (`sharedPartials`). */
  store?: Map<string, Uint8Array>;
}

interface Request_ {
  url: string;
  range: string | null;
  credentials: RequestCredentials | undefined;
}

function server(files: Map<string, Uint8Array>, quirks: Quirks, seen: Request_[]): typeof fetch {
  return (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const headers = new Headers(init?.headers);
    seen.push({ url, range: headers.get("range"), credentials: init?.credentials });
    if (quirks.noCors) {
      return Promise.reject(new TypeError("Failed to fetch"));
    }
    if (quirks.probeHangs && init?.method === "HEAD") {
      return new Promise<Response>((_, fail) => {
        init.signal?.addEventListener("abort", () => fail(new DOMException("aborted", "AbortError")), { once: true });
      });
    }
    if (quirks.memberFails && url.endsWith(".nor.gz")) {
      return Promise.reject(new TypeError("Failed to fetch"));
    }
    if (quirks.storeRefuses && url.endsWith(".nor.gz")) {
      return init?.redirect === "manual"
        ? Promise.resolve(new Response(null, { status: 302, headers: { location: "https://store.example/x" } }))
        : Promise.reject(new TypeError("Failed to fetch"));
    }
    const b = files.get(url);
    if (!b) {
      return Promise.resolve(new Response("no", { status: 404 }));
    }
    const m = /^bytes=(\d+)-$/.exec(headers.get("range") ?? "");
    let start = 0;
    let status = 200;
    const out = new Headers();
    if (m && !quirks.noRanges) {
      start = Number(m[1]);
      if (start >= b.length) {
        return Promise.resolve(new Response(null, { status: 416 }));
      }
      status = 206;
      if (!quirks.hideRange) {
        const said = quirks.wrongStart ? start + 1 : start;
        out.set("content-range", `bytes ${said}-${b.length - 1}/${b.length}`);
      }
    }
    const body = b.subarray(start);
    out.set("content-length", String(body.length));
    let cutAt = Number.POSITIVE_INFINITY;
    if (quirks.cut && quirks.cut.times > 0 && url.endsWith(".nor.gz")) {
      quirks.cut.times--;
      cutAt = Math.max(0, quirks.cut.at - start);
    }
    let stallAt = Number.POSITIVE_INFINITY;
    if (quirks.stall && quirks.stall.times > 0 && url.endsWith(quirks.stall.file)) {
      quirks.stall.times--;
      stallAt = Math.max(0, quirks.stall.at - start);
    }
    let at = 0;
    const send = (c: ReadableStreamDefaultController<Uint8Array>) => {
      if (init?.signal?.aborted) {
        c.error(new DOMException("aborted", "AbortError"));
        return;
      }
      if (at >= cutAt) {
        c.error(new TypeError("the connection was reset"));
        return;
      }
      if (at >= body.length) {
        c.close();
        return;
      }
      const n = Math.min(64 * 1024, body.length - at, cutAt - at, stallAt - at);
      c.enqueue(body.slice(at, at + n));
      at += n;
    };
    const stream = new ReadableStream<Uint8Array>({
      pull(c): Promise<void> | undefined {
        if (at >= stallAt && !init?.signal?.aborted) {
          // nothing more, and no end: only an abort ends the answer
          return new Promise<void>(() => {
            init?.signal?.addEventListener("abort", () => c.error(new DOMException("aborted", "AbortError")), {
              once: true,
            });
          });
        }
        send(c);
        return undefined;
      },
    });
    return Promise.resolve(new Response(stream, { status, headers: out }));
  };
}

/** A fake web core: storage in memory; `hello`, `hash` and `import` answered in order, as the module answers them, each
 *  answer with its request's id (`req`) where the command had one. */
function fakeCore(store: Map<string, Uint8Array>, got: { type: string; [k: string]: unknown }[]) {
  let port: { postMessage(m: unknown, t?: Transferable[]): void; onmessage: ((ev: MessageEvent) => void) | null };
  let queue = Promise.resolve();
  const handle = (data: { command: { type: string; [k: string]: unknown }; files?: unknown[]; req?: number }) => {
    const c = data.command;
    const post = (event: Event) =>
      port.postMessage({ protocol: PROTOCOL, event, ...(data.req !== undefined ? { req: data.req } : {}) }, []);
    got.push(c);
    queue = queue.then(async () => {
      await new Promise((ok) => setTimeout(ok, 1));
      if (c.type === "hello") {
        post({
          type: "ready",
          protocol: PROTOCOL,
          version: "test",
          storage: "memory",
          host: "a test",
          capabilities: [],
          unavailable: [],
        });
      } else if (c.type === "hash") {
        const b = store.get(String(c.path));
        post(
          b
            ? { type: "hash", path: String(c.path), size: b.length, sha256: sha(b), error: null }
            : { type: "hash", path: String(c.path), size: null, sha256: null, error: "no such file" },
        );
      } else if (c.type === "import") {
        const paths = c.paths as string[];
        for (const [i, p] of paths.entries()) {
          const f = data.files?.[i] as Uint8Array | Blob;
          store.set(p, new Uint8Array(f instanceof Blob ? await f.arrayBuffer() : f));
        }
        post({ type: "import_report", images: 1, phones: 0, left_out: [], notes: [] });
      }
    });
  };
  return {
    start(p: unknown) {
      port = p as typeof port;
      port.onmessage = (ev: MessageEvent) => handle(ev.data as Parameters<typeof handle>[0]);
    },
    factory_revision: () => 3,
    machine_behaviour: () => 2,
  };
}

/** Partial files in the core's own storage `store`, as both keep them in the origin-private file system, with the
 *  largest piece ever asked of one, and an error for a file asked while it is still open. */
function sharedPartials(store: Map<string, Uint8Array>): { parts: Partials; largest: () => number } {
  let largest = 0;
  const open = new Set<string>();
  const get = (path: string) => store.get(path) ?? new Uint8Array(0);
  const parts: Partials = {
    kind: "OPFS",
    open(path) {
      if (open.has(path)) return Promise.reject(new Error(`${path} is open already`));
      open.add(path);
      store.set(path, get(path));
      return Promise.resolve({
        size: () => get(path).length,
        read(at, n) {
          largest = Math.max(largest, n);
          return get(path).slice(at, at + n);
        },
        write(at, bytes) {
          largest = Math.max(largest, bytes.length);
          const next = new Uint8Array(Math.max(get(path).length, at + bytes.length));
          next.set(get(path));
          next.set(bytes, at);
          store.set(path, next);
        },
        truncate: (n) => void store.set(path, get(path).slice(0, n)),
        close: () => Promise.resolve(void open.delete(path)),
      });
    },
    file: (path) =>
      open.has(path) ? Promise.reject(new Error(`${path} is open`)) : Promise.resolve(new Blob([get(path).slice()])),
    remove: (path) => Promise.resolve(void store.delete(path)),
  };
  return { parts, largest: () => largest };
}

interface Rig {
  pub: Published;
  store: Map<string, Uint8Array>;
  core: { type: string; [k: string]: unknown }[];
  page: Event[];
  seen: Request_[];
  parts: Partials;
  send(command: object, beside?: object): void;
  until<T extends Event>(pred: (e: Event) => e is T, from?: number): Promise<T>;
}

function rig(quirks: Quirks = {}, edit?: (p: Published) => void, shared?: ReturnType<typeof sharedPartials>): Rig {
  const pub = publish();
  edit?.(pub);
  const store = quirks.store ?? new Map<string, Uint8Array>();
  const core: Rig["core"] = [];
  const page: Event[] = [];
  const seen: Request_[] = [];
  const parts = shared?.parts ?? memoryPartials();
  const port = {
    onmessage: null as ((ev: MessageEvent) => void) | null,
    postMessage(m: unknown) {
      page.push((m as { event: Event }).event);
    },
  };
  startWithImages(port, fakeCore(store, core), {
    fetch: server(pub.files, quirks, seen),
    partials: () => Promise.resolve(parts),
    ...(quirks.stallMs === undefined ? {} : { stallMs: quirks.stallMs }),
    ...(quirks.media === undefined ? {} : { media: quirks.media }),
  });
  const send = (command: object, beside: object = {}) =>
    port.onmessage?.({ data: { protocol: PROTOCOL, command, ...beside } } as MessageEvent);
  const until = async <T extends Event>(pred: (e: Event) => e is T, from = 0): Promise<T> => {
    for (let i = 0; i < 2000; i++) {
      const e = page.slice(from).find(pred);
      if (e) {
        return e;
      }
      await new Promise((ok) => setTimeout(ok, 2));
    }
    throw new Error(`no such event; the page saw ${JSON.stringify(page.map((e) => e.type))}`);
  };
  send({ type: "hello", protocol: PROTOCOL, macos: false, store: "memory", links: "" });
  return { pub, store, core, page, seen, parts, send, until };
}

type OfferEvent = Extract<Event, { type: "catalog" }>;
type ImageEvent = Extract<Event, { type: "image" }>;
const isOffer = (e: Event): e is OfferEvent => e.type === "catalog";
const endOf =
  (id: string) =>
  (e: Event): e is ImageEvent =>
    e.type === "image" && e.id === id && e.transfer.kind !== "running";

async function listed(r: Rig, beside: object = {}): Promise<ImageOffer> {
  const from = r.page.length;
  r.send({ type: "catalog", server: BASE }, beside);
  return r.until(isOffer, from);
}

async function fetched(r: Rig, replace = false): Promise<ImageEvent["transfer"]> {
  const from = r.page.length;
  r.send({ type: "fetch_image", id: ID, replace });
  return (await r.until(endOf(ID), from)).transfer;
}

describe("the ready-made images in the worker", () => {
  let r: Rig;
  beforeEach(() => {
    r = rig();
  });

  it("lists the catalogue with what storage holds", async () => {
    const c = await listed(r);
    expect(c.error).toBeNull();
    expect(c.source).toBe(`${BASE}manifest.json`);
    expect(c.summary).toBe("1 image of 1 model, 0 in the cache");
    expect(c.groups[0]?.title).toBe("Test Phone (AB-12)");
    const row = c.groups[0]?.rows[0];
    expect(row).toMatchObject({ id: ID, action: "download", key: null, fits: true, state: "not downloaded" });
    expect(r.core.filter((c) => c.type === "hash").map((c) => c.path)).toEqual([DIE_KEY]);
    expect(
      r.page.some((e) => e.type === "hash"),
      "the layer's own hashes stay the layer's",
    ).toBe(false);
  });

  it("fetches an image, checks it and installs it through the core's import", async () => {
    await listed(r);
    const end = await fetched(r);
    expect(end).toEqual({ kind: "done", key: DIE_KEY });
    const imp = r.core.find((c) => c.type === "import");
    // with where it came from beside it (the app marks it pre-built)
    const ORIGIN_KEY = DIE_KEY.replace(/final\.nor$/, "origin");
    expect(imp).toMatchObject({ purpose: "images", paths: [DIE_KEY, STAMP_KEY, ORIGIN_KEY] });
    expect(new TextDecoder().decode(r.store.get(ORIGIN_KEY))).toMatch(/^ready-made \S+\n$/);
    expect(sha(r.store.get(DIE_KEY) ?? new Uint8Array())).toBe(sha(r.pub.die));
    expect(r.store.get(STAMP_KEY)).toEqual(r.pub.stamp);
    const running = r.page.filter((e): e is ImageEvent => e.type === "image" && e.transfer.kind === "running");
    expect(running.length).toBeGreaterThan(2);
    expect(running.at(-1)?.transfer).toEqual({
      kind: "running",
      done: r.pub.member.length,
      total: r.pub.member.length,
      resumed: 0,
    });
    expect(
      r.page.some((e) => e.type === "import_report"),
      "the layer's report stays the layer's",
    ).toBe(false);
    expect(r.page.filter(isOffer).length, "a catalogue answers a `catalog` only").toBe(1);
    const after = await listed(r);
    expect(after.groups[0]?.rows[0]).toMatchObject({ action: "power_on", key: DIE_KEY, state: "in the cache" });
    expect((await r.parts.open(PART)).size(), "the partial file is gone").toBe(0);
    // again: storage holds it, nothing comes down
    const members = r.seen.filter((s) => s.url.endsWith(".nor.gz")).length;
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    expect(r.seen.filter((s) => s.url.endsWith(".nor.gz")).length).toBe(members);
  });

  it("lists a registry's flash images with their source, from a part, and downloads from a mirror", async () => {
    r = rig({}, (p) => {
      const m = JSON.parse(new TextDecoder().decode(p.files.get(`${BASE}manifest.json`))) as {
        images: {
          image: { size: number; sha256: string };
          file: { size: number; sha256: string };
          stamp: { size: number; sha256: string };
        }[];
      };
      const img = m.images[0];
      if (!img) {
        throw new Error("the rig's manifest has an image");
      }
      const entry = {
        id: ID,
        kind: "flash-image/1",
        title: "Test Phone (AB-12), V 01.00",
        // its own place is gone: the mirror (relative to the part, which is in a folder of its own) has it
        files: [
          {
            role: "image",
            path: `gone/${ID}.nor.gz`,
            urls: [`${BASE}${ID}.nor.gz`],
            size: img.file.size,
            sha256: img.file.sha256,
            type: "application/gzip",
            encoding: "gzip",
            unpacked: img.image,
          },
          {
            role: "stamp",
            urls: [`${BASE}${ID}.stamp.json`],
            size: img.stamp.size,
            sha256: img.stamp.sha256,
            type: "application/json",
          },
        ],
        licence: "NOASSERTION",
        added: "2026-11-04T09:00:00Z",
        requires: { products: ["AB-12"] },
        data: {
          board: "ab12-0100",
          build: BUILD,
          factory: 3,
          firmware: "01.00",
          hwid: "0100",
          machine_behaviour: 2,
          made: "2026-09-26T00:00:00Z",
          model: "Test Phone",
          product: "AB-12",
        },
      };
      const part = new TextEncoder().encode(JSON.stringify({ schema: "ngfxe.registry.part/1", entries: [entry] }));
      const index = {
        schema: "ngfxe.registry/1",
        name: "Test registry",
        takedown: "mailto:takedown@images.example",
        updated: "2026-11-04T09:00:00Z",
        sequence: 1,
        parts: [{ url: "parts/flash.json", size: part.length, sha256: sha(part), kinds: ["flash-image/1"] }],
        entries: [{ ...entry, id: "other", kind: "ringtone/1" }],
      };
      p.files.set(`${BASE}registry.json`, new TextEncoder().encode(JSON.stringify(index)));
      p.files.set(`${BASE}parts/flash.json`, part);
      p.files.delete(`${BASE}manifest.json`);
    });
    const c = await listed(r);
    expect(c.error).toBeNull();
    expect(c.source).toBe(`${BASE}registry.json`);
    expect(c.registry).toEqual({
      name: "Test registry",
      host: "images.example",
      terms: "",
      takedown: "mailto:takedown@images.example",
      skipped: ["other: `ringtone/1` is a kind this ngfxe does not read"],
    });
    expect(c.groups[0]?.rows[0]?.sources).toEqual([{ name: "Test registry", host: "images.example" }]);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    const asked = r.seen.map((s) => s.url.slice(BASE.length));
    expect(asked.slice(0, 2)).toEqual(["registry.json", "parts/flash.json"]);
    expect(asked).toContain(`parts/gone/${ID}.nor.gz`);
  });

  it("asks the server with the site's cookies when its catalogue was asked so, every request of it alike", async () => {
    r = rig({ cut: { at: 300_000, times: 1 } });
    await listed(r, { credentials: "include" });
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    // the folder's index (not there: a folder of today's format), its manifest, the member twice (cut, then resumed
    // with a range) and the stamp
    expect(r.seen.map((s) => [s.url.slice(BASE.length), s.range, s.credentials])).toEqual([
      ["registry.json", null, "include"],
      ["manifest.json", null, "include"],
      [`${ID}.nor.gz`, null, "include"],
      [`${ID}.nor.gz`, "bytes=300000-", "include"],
      [`${ID}.stamp.json`, null, "include"],
    ]);
    // an offer asked again without them: its downloads go without them too
    r = rig();
    await listed(r, { credentials: "anything else" });
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    expect(new Set(r.seen.map((s) => s.credentials))).toEqual(new Set(["same-origin"]));
  });

  it("says what a server on another origin must send when the page sends its cookies", async () => {
    const g = globalThis as { location?: unknown };
    const had = Object.getOwnPropertyDescriptor(g, "location");
    Object.defineProperty(g, "location", { configurable: true, value: { origin: "https://app.example" } });
    try {
      r = rig({ noCors: true });
      const c = await listed(r, { credentials: "include" });
      expect(c.error).toContain(
        "Access-Control-Allow-Origin: https://app.example, Access-Control-Allow-Credentials: true",
      );
      r = rig({ noCors: true });
      const plain = await listed(r);
      expect(plain.error).toContain("(Access-Control-Allow-Origin, Access-Control-Expose-Headers: Content-Range)");
    } finally {
      if (had) Object.defineProperty(g, "location", had);
      else delete g.location;
    }
  });

  it("resumes a transfer cut short where it stopped", async () => {
    r = rig({ cut: { at: 300_000, times: 1 } });
    await listed(r);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    const asked = r.seen.filter((s) => s.url.endsWith(".nor.gz"));
    expect(asked.map((s) => s.range)).toEqual([null, "bytes=300000-"]);
    const resumed = r.page.filter((e): e is ImageEvent => e.type === "image" && e.transfer.kind === "running");
    expect(resumed.some((e) => e.transfer.kind === "running" && e.transfer.resumed === 300_000)).toBe(true);
    expect(sha(r.store.get(DIE_KEY) ?? new Uint8Array())).toBe(sha(r.pub.die));
  });

  it("asks a download again from its part when its answer stops coming, the connection still open", async () => {
    r = rig({ stall: { file: ".nor.gz", at: 300_000, times: 1 }, stallMs: 100 });
    await listed(r);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    const asked = r.seen.filter((s) => s.url.endsWith(".nor.gz"));
    expect(asked.map((s) => s.range)).toEqual([null, "bytes=300000-"]);
    expect(sha(r.store.get(DIE_KEY) ?? new Uint8Array())).toBe(sha(r.pub.die));
  });

  it("fails a download whose every answer stalls, said so, and keeps its part", async () => {
    r = rig({ stall: { file: ".nor.gz", at: 300_000, times: 3 }, stallMs: 100 });
    await listed(r);
    const end = await fetched(r);
    expect(end.kind).toBe("failed"); // three stalls: three attempts
    expect(end.kind === "failed" ? end.why : "").toMatch(/nor\.gz: nothing came for 100 ms at byte 300000 of \d+$/);
    expect((await r.parts.open(PART)).size(), "the part stays for the next").toBe(300_000);
  });

  it("says a failure whose probe stalls as the network's, within the stall's time", async () => {
    r = rig({ memberFails: true, probeHangs: true, stallMs: 100 });
    await listed(r);
    const t0 = Date.now();
    const end = await fetched(r);
    expect(end.kind).toBe("failed"); // three attempts, each probe given up at the stall's time
    expect(end.kind === "failed" ? end.why : "").toMatch(/nor\.gz: Failed to fetch$/);
    expect(Date.now() - t0).toBeLessThan(3000);
  });

  it("cancels at once, with no fetch, when the cancel comes before an attempt begins", async () => {
    await listed(r);
    const from = r.page.length;
    r.send({ type: "fetch_image", id: ID, replace: false });
    r.send({ type: "cancel_image", id: ID });
    expect((await r.until(endOf(ID), from)).transfer).toEqual({ kind: "cancelled" });
    expect(r.seen.filter((s) => s.url.endsWith(".nor.gz")).length, "no member asked").toBe(0);
  });

  it("asks a stamp again when its answer stalls, and says a second stall", async () => {
    r = rig({ stall: { file: ".stamp.json", at: 10, times: 1 }, stallMs: 100 });
    await listed(r);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    expect(r.seen.filter((s) => s.url.endsWith(".stamp.json")).length).toBe(2);
    r = rig({ stall: { file: ".stamp.json", at: 10, times: 2 }, stallMs: 100 });
    await listed(r);
    const end = await fetched(r);
    expect(end.kind).toBe("failed");
    expect(end.kind === "failed" ? end.why : "").toMatch(/stamp\.json: nothing came for 100 ms, twice/);
    expect(
      r.core.some((c) => c.type === "import"),
      "nothing installed",
    ).toBe(false);
  });

  it("resumes where a cancelled download stopped", async () => {
    r = rig({ cut: { at: 200_000, times: 3 } });
    await listed(r);
    const end = await fetched(r);
    expect(end.kind).toBe("failed"); // three cuts: three attempts
    expect((await r.parts.open(PART)).size(), "the part stays for the next").toBe(200_000);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    expect(r.seen.filter((s) => s.url.endsWith(".nor.gz")).at(-1)?.range).toBe("bytes=200000-");
  });

  it("cancels between two chunks and keeps the part", async () => {
    await listed(r);
    const from = r.page.length;
    r.send({ type: "fetch_image", id: ID, replace: false });
    await r.until(
      (e): e is ImageEvent => e.type === "image" && e.transfer.kind === "running" && e.transfer.done > 0,
      from,
    );
    r.send({ type: "cancel_image", id: ID });
    expect((await r.until(endOf(ID), from)).transfer).toEqual({ kind: "cancelled" });
    expect((await r.parts.open(PART)).size()).toBeGreaterThan(0);
    expect(r.core.some((c) => c.type === "import")).toBe(false);
  });

  it("starts again when the server ignores the range, or resumes at another byte", async () => {
    for (const quirks of [{ noRanges: true }, { wrongStart: true }] as Quirks[]) {
      r = rig({ ...quirks, cut: { at: 100_000, times: 1 } });
      await listed(r);
      expect(await fetched(r), JSON.stringify(quirks)).toEqual({ kind: "done", key: DIE_KEY });
      expect(sha(r.store.get(DIE_KEY) ?? new Uint8Array())).toBe(sha(r.pub.die));
    }
  });

  it("takes a 206 whose Content-Range another origin hides, by its length", async () => {
    r = rig({ hideRange: true, cut: { at: 150_000, times: 1 } });
    await listed(r);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    expect(r.seen.filter((s) => s.url.endsWith(".nor.gz")).map((s) => s.range)).toEqual([null, "bytes=150000-"]);
  });

  it("never holds a file whole where the core reads the same storage, and leaves nothing of it there", async () => {
    const store = new Map<string, Uint8Array>();
    const shared = sharedPartials(store);
    r = rig({ store }, undefined, shared);
    await listed(r);
    expect(await fetched(r)).toEqual({ kind: "done", key: DIE_KEY });
    expect(sha(store.get(DIE_KEY) ?? new Uint8Array())).toBe(sha(r.pub.die));
    expect(
      [...store.keys()].filter((k) => /partial|writing/.test(k)),
      "its part and what it unpacked to",
    ).toEqual([]);
    // the member and the die, each by its path, before the die that was installed
    const hashed = r.core.flatMap((c) => (c.type === "hash" ? [String(c.path)] : []));
    expect(hashed.slice(-3)).toEqual([PART, expect.stringMatching(/^\.writing\/[0-9a-f]+-[0-9a-f]+-part$/), DIE_KEY]);
    expect(r.pub.member.length).toBeGreaterThan(256 * 1024);
    expect(shared.largest()).toBeLessThanOrEqual(256 * 1024);
    // one that is not the manifest's goes the same way, and leaves nothing either
    for (const k of [...store.keys()]) store.delete(k);
    r.pub.files.set(
      `${BASE}${ID}.nor.gz`,
      r.pub.member.map((b, i) => (i === 99 ? b ^ 1 : b)),
    );
    expect(await fetched(r)).toMatchObject({ kind: "failed" });
    expect([...store.keys()]).toEqual([]);
  });

  it("refuses a changed file, deletes it and installs nothing", async () => {
    r = rig({}, (p) => {
      const bad = p.member.slice();
      const at = bad.length >> 1;
      bad[at] = (bad[at] ?? 0) ^ 0x20;
      p.files.set(`${BASE}${ID}.nor.gz`, bad);
    });
    await listed(r);
    const end = await fetched(r);
    expect(end.kind).toBe("failed");
    const why = end.kind === "failed" ? end.why : "";
    expect(why).toContain("the image file's SHA-256 is");
    expect(why).toContain("(nothing was installed)");
    expect((await r.parts.open(PART)).size(), "deleted, never resumed").toBe(0);
    expect(r.core.some((c) => c.type === "import")).toBe(false);
    expect(r.store.has(DIE_KEY)).toBe(false);
  });

  it("refuses a stamp that does not describe the die, and keeps the checked member", async () => {
    r = rig({}, (p) => {
      p.files.set(`${BASE}${ID}.stamp.json`, new TextEncoder().encode("{}"));
    });
    await listed(r);
    const end = await fetched(r);
    expect(end.kind === "failed" && end.why).toMatch(
      /^the stamp is 2 bytes; the manifest says \d+ \(nothing was installed\)$/,
    );
    expect(r.store.has(DIE_KEY)).toBe(false);
    expect((await r.parts.open(PART)).size()).toBe(r.pub.member.length);
  });

  it("replaces another die of the build only when asked", async () => {
    r.store.set(DIE_KEY, new Uint8Array([1, 2, 3]));
    const c = await listed(r);
    expect(c.groups[0]?.rows[0]).toMatchObject({ action: "replace", key: null });
    const end = await fetched(r);
    expect(end).toEqual({
      kind: "failed",
      why: `storage holds another flash image of ${BUILD}: replace it to download this one`,
    });
    expect(await fetched(r, true)).toEqual({ kind: "done", key: DIE_KEY });
    expect(sha(r.store.get(DIE_KEY) ?? new Uint8Array())).toBe(sha(r.pub.die));
  });

  it("passes the page's own hash through while it hashes its own", async () => {
    r.store.set("images/x.nor", new Uint8Array([9]));
    await listed(r);
    const from = r.page.length;
    r.send({ type: "fetch_image", id: ID, replace: false });
    r.send({ type: "hash", path: DIE_KEY });
    r.send({ type: "hash", path: "images/x.nor" });
    await r.until(endOf(ID), from);
    const hashes = r.page.filter((e) => e.type === "hash");
    expect(hashes.map((e) => e.path)).toEqual([DIE_KEY, "images/x.nor"]);
  });

  it("says a store on another origin did not let the page read a download, and does not try it again", async () => {
    // the registry sends the download on to its S3 store, which sends no CORS headers
    r = rig({ storeRefuses: true });
    await listed(r);
    const end = await fetched(r);
    expect(end.kind).toBe("failed");
    const why = end.kind === "failed" ? end.why : "";
    expect(why).toContain("sends this download to its store on another origin");
    expect(why).toContain("Access-Control-Allow-Origin");
    expect(why).toContain("docs/formats/images-manifest.md#serving");
    // one attempt, then the question without following redirects: no futile second and third attempt
    const asked = r.seen.filter((x) => x.url.endsWith(".nor.gz")).length;
    expect(asked).toBe(2);
    expect(r.store.has(DIE_KEY)).toBe(false);
  });

  it("says an image server on another origin did not let the page read its catalogue", async () => {
    const g = globalThis as { location?: unknown };
    const had = Object.getOwnPropertyDescriptor(g, "location");
    Object.defineProperty(g, "location", { configurable: true, value: { origin: "https://app.example" } });
    try {
      r = rig({ noCors: true });
      const c = await listed(r);
      expect(c.error).toContain("the registry at https://images.example did not let this page read it");
      expect(c.error).toContain("CORS");
    } finally {
      if (had) Object.defineProperty(g, "location", had);
      else delete g.location;
    }
  });

  it("says why a catalogue did not load, and refuses an image it does not list", async () => {
    let from = r.page.length;
    r.send({ type: "catalog", server: "D:/images" });
    expect((await r.until(isOffer, from)).error).toBe(
      "a page reads flash images from an http(s) registry, not a folder",
    );
    from = r.page.length;
    r.send({ type: "catalog", server: "https://images.example/elsewhere/" });
    const missing = await r.until(isOffer, from);
    expect(missing.error).toBe("https://images.example/elsewhere/manifest.json: the server answered 404");
    expect(missing.status).toBe(404);
    expect(await fetched(r)).toEqual({
      kind: "failed",
      why: `\`${ID}\` is not in the registry index: read the registry first`,
    });
  });
});

/** The lay a page that offers its phones sends beside `catalog`; its revision is not the factory's (3). */
const LAYS = [{ procedure: "test-lay", factory: 7, machine_behaviour: 9 }];
const TWO = "ab12-0200-r7-m9";
/** Where its files go: the factory's folder, not `r7`. */
const DIR = "dies/ab12-0200/r3";

/** The rig's server with a registry's index in place of the manifest's: the rig's image, and in a part of their kind a
 *  die of two media, whose NOR and NAND are `nor` and `nand`, with the translator's profile `list` where given. */
function withTwo(quirks: Quirks = {}, list?: Uint8Array): { r: Rig; nor: Uint8Array; nand: Uint8Array } {
  const nor = die().map((b) => b ^ 0x55);
  const nand = die().slice(0, 300_000);
  const blob = (b: Uint8Array) => ({ size: b.length, sha256: sha(b) });
  const r = rig({ media: true, ...quirks }, (p) => {
    const enc = (v: unknown) => new TextEncoder().encode(JSON.stringify(v));
    const gz = (b: Uint8Array) => new Uint8Array(gzipSync(b));
    const file = (role: string, name: string, b: Uint8Array, of?: Uint8Array) => {
      p.files.set(`${BASE}${name}`, b);
      return {
        role,
        path: name,
        ...blob(b),
        type: of ? "application/gzip" : "application/json",
        ...(of ? { encoding: "gzip", unpacked: blob(of) } : {}),
      };
    };
    const stampOf = (build: string, factory: number, machine: number, d: Uint8Array, media?: object) =>
      enc({
        schema: "ngfxe.factory.stamp/1",
        build,
        key: { factory, machine },
        die: { image: blob(d), ...(media ? { media: [media] } : {}) },
      });
    const entry = (id: string, kind: string, build: string, files: object[], data: object) => ({
      id,
      kind,
      title: "Test Phone (AB-12), V 01.00",
      files,
      licence: "NOASSERTION",
      added: "2026-11-04T09:00:00Z",
      requires: { products: ["AB-12"] },
      data: {
        board: "ab12-0100",
        build,
        firmware: "01.00",
        hwid: "0100",
        model: "Test Phone",
        product: "AB-12",
        ...data,
      },
    });
    const one = entry(
      ID,
      "flash-image/1",
      BUILD,
      [file("image", `${ID}.nor.gz`, p.member, p.die), file("stamp", `${ID}.stamp.json`, stampOf(BUILD, 3, 2, p.die))],
      { factory: 3, machine_behaviour: 2 },
    );
    const two = entry(
      TWO,
      "flash-image/2",
      "ab12-0200",
      [
        file("image", `${TWO}.nor.gz`, gz(nor), nor),
        { ...file("medium", `${TWO}.nand.gz`, gz(nand), nand), name: "final.nand" },
        file("stamp", `${TWO}.stamp.json`, stampOf("ab12-0200", 7, 9, nor, { slot: "soc.nand", image: blob(nand) })),
        // a file of a role no reader knows yet, which is not on the server: left out, never asked for
        { ...file("state", `${TWO}.state.gz`, gz(nand)), optional: true },
        ...(list === undefined ? [] : [{ ...file("profile", `${TWO}.xlp.gz`, gz(list), list), optional: true }]),
      ],
      { factory: 7, machine_behaviour: 9, procedure: "test-lay" },
    );
    p.files.delete(`${BASE}${TWO}.state.gz`);
    const part = enc({ schema: "ngfxe.registry.part/1", entries: [two] });
    const url = `part-${sha(part)}.json`;
    p.files.set(`${BASE}${url}`, part);
    p.files.set(
      `${BASE}registry.json`,
      enc({
        schema: "ngfxe.registry/1",
        name: "a test",
        updated: "2026-11-04T09:00:00Z",
        sequence: 1,
        parts: [{ url, ...blob(part), kinds: ["flash-image/2"] }],
        entries: [one],
      }),
    );
  });
  return { r, nor, nand };
}

async function fetchedTwo(r: Rig, replace = false): Promise<ImageEvent["transfer"]> {
  const from = r.page.length;
  r.send({ type: "fetch_image", id: TWO, replace });
  return (await r.until(endOf(TWO), from)).transfer;
}

const rowsOf = (c: ImageOffer) => c.groups.flatMap((g) => g.rows);
const rowOfTwo = (c: ImageOffer) => rowsOf(c).find((x) => x.id === TWO);

describe("an image of two media in the worker", () => {
  it("is not asked for, offered or mentioned where the page does not offer its phones", async () => {
    const { r } = withTwo();
    const c = await listed(r);
    expect(rowsOf(c).map((x) => x.id)).toEqual([ID]);
    expect(c.registry?.skipped).toEqual([]);
    expect(r.seen.some((s) => s.url.includes("part-"))).toBe(false);
  });

  it("is judged by its lay, downloaded whole into the factory's folder, and its progress is one download's", async () => {
    const { r, nor, nand } = withTwo();
    const c = await listed(r, { lays: LAYS });
    expect(rowOfTwo(c)).toMatchObject({ fits: true, note: null, action: "download", size: nor.length + nand.length });
    expect(await fetchedTwo(r)).toEqual({ kind: "done", key: `${DIR}/final.nor` });
    const imp = r.core.find((x) => x.type === "import");
    expect(imp?.paths, "the other media first, the stamp after the die").toEqual([
      `${DIR}/final.nand`,
      `${DIR}/final.nor`,
      `${DIR}/stamp.json`,
      `${DIR}/origin`,
    ]);
    expect(sha(r.store.get(`${DIR}/final.nor`) ?? new Uint8Array())).toBe(sha(nor));
    expect(sha(r.store.get(`${DIR}/final.nand`) ?? new Uint8Array())).toBe(sha(nand));
    const running = r.page.flatMap((e) => (e.type === "image" && e.transfer.kind === "running" ? [e.transfer] : []));
    const total = rowOfTwo(c)?.download;
    expect(new Set(running.map((t) => t.total))).toEqual(new Set([total]));
    const done = running.map((t) => t.done);
    expect(done).toEqual([...done].sort((a, b) => a - b));
    expect(done.at(-1)).toBe(total);
    expect(rowOfTwo(await listed(r, { lays: LAYS }))).toMatchObject({ action: "power_on", key: `${DIR}/final.nor` });
    expect(
      r.seen.some((s) => s.url.includes(".state")),
      "the optional file",
    ).toBe(false);
    for (const n of ["nor", "nand"]) {
      expect((await r.parts.open(`dies/.partial/${TWO}.${n}.gz.part`)).size(), `${n}'s part is gone`).toBe(0);
    }
  });

  it("never replaces the person's own image unasked, and fetches half an install again without asking", async () => {
    const { r, nor, nand } = withTwo();
    const own = { nor: new Uint8Array(nor.length).fill(1), nand: new Uint8Array(nand.length).fill(2) };
    r.store.set(`${DIR}/final.nor`, own.nor);
    r.store.set(`${DIR}/final.nand`, own.nand);
    expect(rowOfTwo(await listed(r, { lays: LAYS }))).toMatchObject({ action: "replace", key: null });
    expect(await fetchedTwo(r)).toEqual({
      kind: "failed",
      why: "storage holds another flash image of ab12-0200: replace it to download this one",
    });
    expect([r.store.get(`${DIR}/final.nor`), r.store.get(`${DIR}/final.nand`)]).toEqual([own.nor, own.nand]);
    expect(
      r.seen.some((s) => s.url.endsWith(".gz")),
      "nothing came",
    ).toBe(false);
    expect(await fetchedTwo(r, true)).toMatchObject({ kind: "done" });
    expect(r.store.get(`${DIR}/final.nand`)).toEqual(nand);
    // its own NOR, the NAND wrong and then gone
    for (const half of [own.nand, undefined]) {
      if (half) r.store.set(`${DIR}/final.nand`, half);
      else r.store.delete(`${DIR}/final.nand`);
      expect(rowOfTwo(await listed(r, { lays: LAYS }))).toMatchObject({ action: "download", key: null });
      expect(await fetchedTwo(r)).toMatchObject({ kind: "done" });
      expect(r.store.get(`${DIR}/final.nand`)).toEqual(nand);
    }
  });

  it("installs nothing when one medium fails its check, and keeps the other's part for the next try", async () => {
    const { r } = withTwo();
    await listed(r, { lays: LAYS });
    const at = `${BASE}${TWO}.nand.gz`;
    const good = r.pub.files.get(at) ?? new Uint8Array();
    r.pub.files.set(
      at,
      good.map((b, i) => (i === 40 ? b ^ 1 : b)),
    );
    const end = await fetchedTwo(r);
    expect(end.kind === "failed" ? end.why : "").toMatch(
      /^the other medium's file's SHA-256 is .* \(nothing was installed\)$/,
    );
    expect([...r.store.keys()]).toEqual([]);
    r.pub.files.set(at, good);
    const from = r.seen.length;
    expect(await fetchedTwo(r)).toMatchObject({ kind: "done" });
    expect(
      r.seen.slice(from).some((s) => s.url.endsWith(".nor.gz")),
      "the NOR had come",
    ).toBe(false);
  });

  it("brings its translator's profile, and is installed without one that does not come as listed", async () => {
    const list = new TextEncoder().encode("XLP3 a list ".repeat(40));
    const at = `${BASE}${TWO}.xlp.gz`;
    const bent = (b: Uint8Array) => b.map((x, i) => (i === 20 ? x ^ 1 : x));
    const ways: [string, (b: Uint8Array) => Uint8Array | null, boolean][] = [
      ["as listed", (b) => b, true],
      ["not there", () => null, false],
      ["a byte changed", bent, false],
      ["cut short", (b) => b.slice(0, -1), false],
    ];
    for (const [what, change, kept] of ways) {
      const { r, nor } = withTwo({}, list);
      const served = change(r.pub.files.get(at) ?? new Uint8Array());
      if (served === null) r.pub.files.delete(at);
      else r.pub.files.set(at, served);
      expect(rowOfTwo(await listed(r, { lays: LAYS })), what).toMatchObject({ action: "download" });
      expect(await fetchedTwo(r), what).toEqual({ kind: "done", key: `${DIR}/final.nor` });
      expect(r.store.get(`${DIR}/final.nor`)?.length, what).toBe(nor.length);
      expect(r.store.get(`${DIR}/dsp-xlat.xlp`), what).toEqual(kept ? list : undefined);
      expect(rowOfTwo(await listed(r, { lays: LAYS })), what).toMatchObject({ action: "power_on" });
    }
  });

  it("is refused before anything comes by a core that keeps no other media", async () => {
    const { r } = withTwo({ media: false });
    await listed(r, { lays: LAYS });
    expect(await fetchedTwo(r)).toMatchObject({ kind: "failed" });
    expect(r.seen.some((s) => s.url.endsWith(".gz"))).toBe(false);
  });
});
