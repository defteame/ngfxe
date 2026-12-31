// SPDX-License-Identifier: MPL-2.0
// What the service worker answers when the browser's storage refuses: the site's file or page, whole, whichever step it
// refuses (to open, to look, to keep, or half way through a body); offline, the kept page and files as ever.

import { describe, expect, it } from "vitest";

import { fileFrom, keep, keptUnder, pageFrom, type Keeping } from "./keeping";

const KEY = "https://app.test/assets/worker-AAAA.js";
const asked = () => new Request(KEY);
const refused = () => Promise.reject(new DOMException("the storage refuses", "UnknownError"));

/** What the site has: three parts, each larger than a stream's own buffer. */
const PARTS = [1, 2, 3].map((n) => new Uint8Array(100_000).fill(n));
const WHOLE = new Uint8Array(PARTS.flatMap((p) => [...p]));

/** An answer as the site gives it, part after part (`basic`: of the page's own origin). */
function answer(status = 200): Response {
  const parts = [...PARTS];
  const body = new ReadableStream<Uint8Array>({
    pull(c) {
      const next = parts.shift();
      if (next) c.enqueue(next);
      else c.close();
    },
  });
  return Object.defineProperty(new Response(body, { status }), "type", { value: "basic" });
}

const bytes = async (r: Response) => new Uint8Array(await r.arrayBuffer());

/** A browser with a storage of its own, `over` in place of its parts, and the number of times the site was asked. */
function browser(over: { open?: Keeping["open"]; fetch?: Keeping["fetch"] } & Partial<Pick<Cache, "match" | "put">>) {
  const kept = new Map<string, Uint8Array>();
  const seen = { fetched: 0 };
  const cache: Pick<Cache, "match" | "put"> = {
    match:
      over.match ??
      ((key) => {
        const b = kept.get(key as string);
        return Promise.resolve(b && new Response(new Uint8Array(b)));
      }),
    put:
      over.put ??
      (async (key, r) => {
        kept.set(key as string, await bytes(r));
      }),
  };
  const k: Keeping = {
    open: over.open ?? (() => Promise.resolve(cache)),
    fetch: (req) => {
      seen.fetched++;
      return over.fetch ? over.fetch(req) : Promise.resolve(answer());
    },
  };
  return { k, kept, seen };
}

/** Each step at which the storage refuses. */
const REFUSALS: Record<string, Parameters<typeof browser>[0]> = {
  "to open": { open: refused },
  "to look": { match: refused },
  "to keep": { put: refused },
  "half way through a body": {
    put: async (_key, r) => {
      const from = r.body?.getReader();
      await from?.read();
      void from?.cancel();
      await refused();
    },
  },
};

describe("a file of the build", () => {
  it("is the kept copy, the site not asked; the first time the site's, whole, and kept whole", async () => {
    const b = browser({});
    expect(await bytes(await fileFrom(b.k, asked(), KEY))).toEqual(WHOLE);
    expect(b.kept.get(KEY)).toEqual(WHOLE);
    expect(await bytes(await fileFrom(b.k, asked(), KEY))).toEqual(WHOLE);
    expect(b.seen.fetched).toBe(1);
  });

  for (const [step, over] of Object.entries(REFUSALS)) {
    it(`comes whole from the site when the storage refuses ${step}`, async () => {
      const b = browser(over);
      const r = await fileFrom(b.k, asked(), KEY);
      expect(r.status).toBe(200);
      expect(await bytes(r)).toEqual(WHOLE);
      expect(b.seen.fetched).toBe(1);
    });
  }

  it("is kept by a storage that refuses a body still arriving, with its status and headers", async () => {
    const kept = new Map<string, Response>();
    const put = async (key: RequestInfo | URL, r: Response) => {
      const copy = r.clone();
      const first = await r.body?.getReader().read();
      if (first?.value?.length !== WHOLE.length) await refused();
      kept.set(key as string, copy);
    };
    await expect(put(KEY, answer())).rejects.toThrow("the storage refuses");
    expect(await bytes(await fileFrom(browser({ put }).k, asked(), KEY))).toEqual(WHOLE);
    const r = kept.get(KEY);
    expect(r && (await bytes(r))).toEqual(WHOLE);
    await keep({ put }, "wasm", new Response(WHOLE, { headers: { "Content-Type": "application/wasm" } }));
    expect(kept.get("wasm")?.status).toBe(200);
    expect(kept.get("wasm")?.headers.get("Content-Type")).toBe("application/wasm");
  });

  it("is never kept unless it came whole", async () => {
    const b = browser({ fetch: () => Promise.resolve(answer(403)) });
    expect((await fileFrom(b.k, asked(), KEY)).status).toBe(403);
    expect(b.kept.size).toBe(0);
  });

  it("fails as the network does when neither has it", async () => {
    const offline = () => Promise.reject(new TypeError("offline"));
    await expect(fileFrom(browser({ fetch: offline }).k, asked(), KEY)).rejects.toThrow("offline");
    await expect(fileFrom(browser({ open: refused, fetch: offline }).k, asked(), KEY)).rejects.toThrow("offline");
  });
});

describe("the page", () => {
  const offline = () => Promise.reject(new TypeError("offline"));
  const held = () => Promise.resolve(new Response("the kept page"));
  const visit = async (over: Parameters<typeof browser>[0], waitMs = 20) =>
    pageFrom(browser(over).k, asked(), KEY, waitMs);

  it("is the site's; the kept one offline, on a failing server and on a network slower than the wait", async () => {
    const slow = () => new Promise<Response>((ok) => setTimeout(() => ok(new Response("the site's")), 200));
    expect(await bytes(await visit({ match: held }))).toEqual(WHOLE);
    expect(await (await visit({ match: held, fetch: offline })).text()).toBe("the kept page");
    expect(await (await visit({ match: held, fetch: () => Promise.resolve(answer(503)) })).text()).toBe(
      "the kept page",
    );
    expect(await (await visit({ match: held, fetch: slow })).text()).toBe("the kept page");
  });

  it("is the site's, however slow, when the storage refuses", async () => {
    const slow = () => new Promise<Response>((ok) => setTimeout(() => ok(new Response("the site's")), 60));
    for (const over of [{ open: refused }, { match: refused }]) {
      expect(await (await visit({ ...over, fetch: slow })).text()).toBe("the site's");
      expect((await visit({ ...over, fetch: offline })).type).toBe("error");
    }
  });

  it("counts as not kept when the storage refuses", async () => {
    expect(await keptUnder(browser({ open: refused }).k, KEY)).toBeNull();
    expect(await keptUnder(browser({ match: refused }).k, KEY)).toBeNull();
    expect(await keptUnder(browser({}).k, KEY)).toBeNull();
  });
});
