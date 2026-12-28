// SPDX-License-Identifier: MPL-2.0
// The app's environment file: read, its relay and links turned into the core's options.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { BRIDGE_LINKS, FAMILIES } from "@ngfxe/core";
import { describe, expect, it, vi } from "vitest";

import { ENV_KEY, ENV_WAIT_MS, imagesOf, internetOf, linksOf, loadEnv, NGFXE_REGISTRY, parseEnv, siteOf } from "./env";
import { offeredFamilies } from "./family";
import { resolveFlags } from "./flags";

const PROD = {
  schema: "ngfxe.env/1",
  env: "prod",
  internet: { relay: "https://gw.ngfxe.com/api/internet/v1", wire: 1, cookie: "__Secure-ngfxe_code_prod" },
  links: null,
  flags: { "images.premade": false, "no.such": "kept: the resolver passes it over", odd: [1] },
  gate: { cookie: "__Secure-ngfxe_code_prod", domain: "ngfxe.com", days: 90 },
  notice: "an unknown key",
};

/** A page's storage of its own. */
function keyStore() {
  const kept = new Map<string, string>();
  return {
    get: (k: string) => kept.get(k) ?? null,
    set: (k: string, v: string) => void kept.set(k, v),
    remove: (k: string) => void kept.delete(k),
  };
}

const AT = "https://app.ngfxe.com/";
const answers = (r: () => Response | Promise<Response>) => (() => Promise.resolve().then(r)) as typeof fetch;

describe("the environment file", () => {
  it("reads this build's schema, unknown keys ignored", () => {
    const env = parseEnv(PROD);
    expect(env).toEqual({
      schema: "ngfxe.env/1",
      env: "prod",
      public: false,
      overrides: "any",
      flags: { "images.premade": false, "no.such": "kept: the resolver passes it over" },
      internet: PROD.internet,
      links: null,
      gate: PROD.gate,
    });
    // the gate: a __Secure- cookie, a domain, a lifetime; null where nothing is gated
    expect(parseEnv({ ...PROD, gate: null })?.gate).toBeUndefined();
    expect(parseEnv({ ...PROD, gate: { ...PROD.gate, cookie: "ngfxe_code_prod" } })).toBeNull();
    expect(parseEnv({ ...PROD, gate: { ...PROD.gate, days: 0 } })).toBeNull();
    // read as the access link's page reads pass/gate.json
    expect(parseEnv({ ...PROD, gate: { ...PROD.gate, domain: ".ngfxe.com" } })).toBeNull();
    expect(parseEnv({ ...PROD, overrides: "listed" })?.overrides).toBe("listed");
    expect(parseEnv({ ...PROD, schema: "ngfxe.env/2" })).toBeNull();
    expect(parseEnv({ ...PROD, internet: { relay: 1 } })).toBeNull();
    expect(parseEnv({ ...PROD, links: 7 })).toBeNull();
    expect(parseEnv("env")).toBeNull();
  });

  it("names the landing site beside a hosted app: an origin, never in the desktop app", () => {
    const hosted = parseEnv({ ...PROD, site: "https://ngfxe.com" });
    expect(hosted?.site).toBe("https://ngfxe.com");
    expect(siteOf(hosted, false)).toBe("https://ngfxe.com");
    expect(siteOf(parseEnv({ ...PROD, site: "http://127.0.0.1:8431" }), false)).toBe("http://127.0.0.1:8431");
    // none named, none read, or not an origin: no link
    expect(siteOf(parseEnv(PROD), false)).toBeNull();
    expect(siteOf(null, false)).toBeNull();
    for (const site of ["https://ngfxe.com/", "https://ngfxe.com/start", "http://ngfxe.com", "ngfxe.com", 7]) {
      expect(siteOf(parseEnv({ ...PROD, site }), false)).toBeNull();
    }
    // the desktop app's window is no site's
    expect(siteOf(hosted, true)).toBeNull();
  });

  it("names the registry's server, asked with the site's cookies; the address's own without them", () => {
    const dev = parseEnv({ ...PROD, overrides: "any", registry: "https://files.ngfxe.com/manifest-dev.json" });
    expect(dev?.registry).toBe("https://files.ngfxe.com/manifest-dev.json");
    const page = "https://app-dev.ngfxe.com/";
    expect(imagesOf(dev, resolveFlags("", dev, null), page)).toEqual({
      images: "https://files.ngfxe.com/manifest-dev.json",
      imagesCredentials: "include",
    });
    // the address's server (where overrides are allowed) stands in for it, as any server elsewhere: no cookies
    expect(imagesOf(dev, resolveFlags("?images=https://x.test/pub/", dev, null), page)).toEqual({
      images: "https://x.test/pub/",
    });
    expect(imagesOf(dev, resolveFlags("?images=/elsewhere/", dev, null), page)).toEqual({
      images: "https://app-dev.ngfxe.com/elsewhere/",
    });
    // none named: ngfxe's public registry, asked as any public site is (no environment file, or one that names
    // none: a build of one's own, served with no file of ngfxe's)
    expect(NGFXE_REGISTRY).toBe("https://files.ngfxe.com/registry.json");
    expect(imagesOf(parseEnv(PROD), resolveFlags("", parseEnv(PROD), null), page)).toEqual({ images: NGFXE_REGISTRY });
    expect(imagesOf(null, resolveFlags("", null, null), page)).toEqual({ images: NGFXE_REGISTRY });
    // the desktop app's host keeps its registries: the page names none, and nothing is asked of ngfxe's before it is on
    expect(imagesOf(null, resolveFlags("", null, null), page, true)).toEqual({});
    expect(imagesOf(null, resolveFlags("?images=https://x.test/pub/", null, null), page, true)).toEqual({
      images: "https://x.test/pub/",
    });
    // its forms on another site: a folder or a manifest, https:// or loopback; another form names none
    for (const ok of ["https://files.ngfxe.com", "https://files.ngfxe.com/", "http://127.0.0.1:8444/manifest.json"]) {
      expect(parseEnv({ ...PROD, registry: ok })?.registry, ok).toBe(ok);
    }
    for (const bad of [
      "http://files.ngfxe.com/manifest.json",
      "https://files.ngfxe.com/manifest.json?sig=1",
      "https://files.ngfxe.com/pub",
      "https://files.ngfxe.com/a/../manifest.json",
      "https://Files.ngfxe.com/",
      7,
    ]) {
      expect(parseEnv({ ...PROD, registry: bad })?.registry, String(bad)).toBeUndefined();
    }
  });

  it("names the registry: a URL, a path on the page's own site, or none; an older file's images, nothing", () => {
    const page = "https://app.ngfxe.com/";
    const own = parseEnv({ ...PROD, registry: "/images/registry.json" });
    expect(own?.registry).toBe("/images/registry.json");
    expect(imagesOf(own, resolveFlags("", own, null), page)).toEqual({
      images: "https://app.ngfxe.com/images/registry.json",
      imagesCredentials: "include",
    });
    const dev = parseEnv({ ...PROD, registry: "https://files.ngfxe.com/registry-dev.json" });
    expect(imagesOf(dev, resolveFlags("", dev, null), page)).toEqual({
      images: "https://files.ngfxe.com/registry-dev.json",
      imagesCredentials: "include",
    });
    const off = parseEnv({ ...PROD, registry: null });
    expect(off?.registry).toBeNull();
    expect(imagesOf(off, resolveFlags("", off, null), page)).toEqual({ images: "" });
    for (const bad of ["/images", "//cdn.example/r.json", "/a/../r.json", "http://files.ngfxe.com/registry.json", 7]) {
      expect(parseEnv({ ...PROD, registry: bad })?.registry, String(bad)).toBeUndefined();
    }
    // an older file's `images` (the registry's former name) names nothing: ngfxe's public registry, as with none
    const older = parseEnv({ ...PROD, images: "https://files.ngfxe.com/manifest-dev.json" });
    expect(older).not.toHaveProperty("images");
    expect(imagesOf(older, resolveFlags("", older, null), page)).toEqual({ images: NGFXE_REGISTRY });
  });

  const read = (name: "dev" | "prod") => {
    const file = join(import.meta.dirname, "..", "..", "..", "..", "..", "..", "deploy", "env", `${name}.json`);
    return parseEnv(JSON.parse(readFileSync(file, "utf8")));
  };

  it("offers every family on dev, prod the released phones', and none where its file switches them off, whatever is asked", () => {
    const dev = read("dev");
    const prod = read("prod");
    expect(prod?.env).toBe("prod");
    expect(dev?.env).toBe("dev");
    const released = FAMILIES.filter((f) => f.flag === "models.early");
    expect(released.length).toBeGreaterThan(0);
    expect(released.every((f) => f.table.models.some((m) => m.builds.some((b) => b.die)))).toBe(true);
    const names = released.map((f) => f.name);
    expect(offeredFamilies(resolveFlags("", dev, null), false)).toEqual(FAMILIES.map((f) => f.name));
    expect(offeredFamilies(resolveFlags("", prod, null), false)).toEqual(names);
    // a phone still being made is asked for in vain on prod
    const wanted = resolveFlags("?flag.models.next=on", prod, { "models.next": true });
    expect(offeredFamilies(wanted, false)).toEqual(names);
    // prod's own file with the one line that switches them off
    if (prod === null) throw new Error("prod's environment file is not read");
    const off = { ...prod, flags: { ...prod.flags, "models.early": false } };
    expect(offeredFamilies(resolveFlags("", off, null), false)).toEqual([]);
    const asked = resolveFlags("?flag.models.early=on", off, { "models.early": true });
    expect(offeredFamilies(asked, false)).toEqual([]);
  });

  it("reads prod's registry straight from files.ngfxe.com, as dev's", () => {
    const prod = read("prod");
    expect(prod?.public).toBe(true);
    expect(prod?.gate).toBeUndefined();
    expect(prod?.registry).toBe(NGFXE_REGISTRY);
    // asked with the site's cookies, as every registry an environment names (files. names the app's origin and allows
    // them); prod has no gate, so it sets no cookie for them to carry
    expect(imagesOf(prod, resolveFlags("", prod, null), "https://app.ngfxe.com/")).toEqual({
      images: "https://files.ngfxe.com/registry.json",
      imagesCredentials: "include",
    });
    const dev = read("dev");
    expect(imagesOf(dev, resolveFlags("", dev, null), "https://app-dev.ngfxe.com/")).toEqual({
      images: "https://files.ngfxe.com/registry-dev.json",
      imagesCredentials: "include",
    });
  });

  it("is none where the server serves none", async () => {
    const missing = (() => Promise.resolve(new Response("no such file", { status: 404 }))) as typeof fetch;
    expect(await loadEnv(missing, "http://127.0.0.1:8431/app/")).toBeNull();
    const broken = (() => Promise.reject(new TypeError("offline"))) as typeof fetch;
    expect(await loadEnv(broken, "http://127.0.0.1:8431/app/")).toBeNull();
    let asked = "";
    const served = ((u: URL) => {
      asked = u.href;
      return Promise.resolve(Response.json(PROD));
    }) as unknown as typeof fetch;
    expect((await loadEnv(served, "https://app.ngfxe.com/"))?.env).toBe("prod");
    expect(asked).toBe("https://app.ngfxe.com/env.json");
  });

  it("does not hold the start on a network that takes the request and never answers: the copy last read, else none", async () => {
    vi.useFakeTimers();
    try {
      const never = answers(() => new Promise<Response>(() => undefined));
      const store = keyStore();
      const ends = async (ms: number, fetcher = never) => {
        let got: unknown = "waiting";
        void loadEnv(fetcher, AT, store).then((env) => {
          got = env;
        });
        await vi.advanceTimersByTimeAsync(ms - 1);
        expect(got).toBe("waiting");
        await vi.advanceTimersByTimeAsync(1);
        return got;
      };
      // nothing kept: the longer wait, then the built-in defaults
      expect(await ends(ENV_WAIT_MS.first)).toBeNull();
      // read once, it is there for the next start
      expect(
        (
          await loadEnv(
            answers(() => Response.json(PROD)),
            AT,
            store,
          )
        )?.env,
      ).toBe("prod");
      expect(await ends(ENV_WAIT_MS.kept)).toEqual(parseEnv(PROD));
      // an answer too late for this start is kept for the next
      let give: (r: Response) => void = () => undefined;
      const slow = answers(
        () =>
          new Promise<Response>((ok) => {
            give = ok;
          }),
      );
      expect(await ends(ENV_WAIT_MS.kept, slow)).toMatchObject({ env: "prod" });
      give(Response.json({ ...PROD, env: "dev" }));
      await vi.advanceTimersByTimeAsync(1);
      expect(await ends(ENV_WAIT_MS.kept)).toMatchObject({ env: "dev" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("starts with the copy last read offline and where the server fails, and with the server's word where it answers", async () => {
    const store = keyStore();
    await loadEnv(
      answers(() => Response.json(PROD)),
      AT,
      store,
    );
    expect(
      await loadEnv(
        answers(() => Promise.reject(new TypeError("offline"))),
        AT,
        store,
      ),
    ).toEqual(parseEnv(PROD));
    expect(
      await loadEnv(
        answers(() => new Response("", { status: 503 })),
        AT,
        store,
      ),
    ).toEqual(parseEnv(PROD));
    // the gate's refusal is no file, and the copy stands; a file this build does not read is not kept
    expect(
      await loadEnv(
        answers(() => new Response("", { status: 403 })),
        AT,
        store,
      ),
    ).toBeNull();
    expect(
      await loadEnv(
        answers(() => Response.json({ ...PROD, schema: "ngfxe.env/2" })),
        AT,
        store,
      ),
    ).toBeNull();
    expect(parseEnv(JSON.parse(store.get(ENV_KEY) ?? "null"))).toEqual(parseEnv(PROD));
    // the server has none: the copy goes
    expect(
      await loadEnv(
        answers(() => new Response("", { status: 404 })),
        AT,
        store,
      ),
    ).toBeNull();
    expect(store.get(ENV_KEY)).toBeNull();
    // a copy that is no such file is none
    store.set(ENV_KEY, "{");
    expect(
      await loadEnv(
        answers(() => Promise.reject(new TypeError("offline"))),
        AT,
        store,
      ),
    ).toBeNull();
  });

  it("names the relay, and whether the page holds its code", () => {
    const env = parseEnv(PROD);
    expect(internetOf(env, "theme=dark; __Secure-ngfxe_code_prod=abc")).toEqual({
      kind: "relay",
      relay: "https://gw.ngfxe.com/api/internet/v1",
      cookie: "__Secure-ngfxe_code_prod",
      code: true,
    });
    expect(internetOf(env, "__Secure-ngfxe_code_dev=abc")).toMatchObject({ kind: "relay", code: false });
    expect(internetOf(parseEnv({ ...PROD, internet: null }), "")).toEqual({ kind: "off", reason: "" });
    const local = parseEnv({ ...PROD, internet: { relay: "http://127.0.0.1:8434/api/internet/v1", wire: 1 } });
    expect(internetOf(local, "")).toMatchObject({ kind: "relay", cookie: null, code: true });
    // no environment, no relay: the web backend's proxy it meant before is retired
    expect(internetOf(null, "")).toEqual({ kind: "off", reason: "" });
    expect(internetOf(env, "x__Secure-ngfxe_code_prod=abc")).toMatchObject({ code: false });
  });

  it("turns the host links off on a hosted site", () => {
    expect(linksOf("", parseEnv(PROD))).toBe("");
    expect(linksOf("?links=ws://127.0.0.1:9432", parseEnv(PROD))).toBe("ws://127.0.0.1:9432");
    // No server serves the page and its links from one origin any more -- `ngfxe bridge` does
    const { links: _, ...noLinks } = PROD;
    expect(linksOf("", parseEnv(noLinks))).toBe(BRIDGE_LINKS);
    expect(linksOf("", null)).toBe(BRIDGE_LINKS);
    // the local environment names the bridge, so its policy's connect-src allows it
    const file = join(import.meta.dirname, "..", "..", "..", "..", "..", "..", "deploy", "env", "local.json");
    const local = parseEnv(JSON.parse(readFileSync(file, "utf8")));
    expect(local?.links).toBe(BRIDGE_LINKS);
    expect(linksOf("", local)).toBe(BRIDGE_LINKS);
  });
});
