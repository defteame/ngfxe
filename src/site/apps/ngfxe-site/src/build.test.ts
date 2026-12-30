// SPDX-License-Identifier: MPL-2.0
// @vitest-environment node
// The landing site's build (`vite.config.ts`) for dev and prod, as the deploy builds it: a static page with that
// environment's links, its stylesheet and fonts, the app's mark as its icons; no script, nothing fetched from another
// site, no cookie; `robots.txt`, `sitemap.xml` and the picture of a shared link beside it. Where the environment is gated (dev; prod is public), the app's access link page under `pass/`
// (the one script, which keeps the code's cookie); and ngfxe's schemas under `schemas/`, each where its `$id` says.

import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { build } from "vite";
import { afterAll, describe, expect, it } from "vitest";

import { gateJson, publishedSchemas, styleApart } from "../vite.config";
import { targetsFor, type Env } from "./targets";
import { WORDS } from "./words";

const root = fileURLToPath(new URL("..", import.meta.url));
/** ngfxe's schemas, one source: the repository's `schemas/`. */
const SCHEMAS = fileURLToPath(new URL("../../../../../schemas/", import.meta.url));
const made: string[] = [];

afterAll(() => {
  for (const d of made) rmSync(d, { recursive: true, force: true });
});

/** The site built for `env` (its mode) into a folder of its own: the folder. */
async function built(env: Env): Promise<string> {
  const out = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), `ngfxe-site-${env}-`));
  made.push(out);
  await build({
    root,
    configFile: join(root, "vite.config.ts"),
    mode: env,
    logLevel: "error",
    build: { outDir: out, emptyOutDir: true },
  });
  return out;
}

/** Every file under `dir`, by its path from it. */
function files(dir: string, at = ""): string[] {
  return readdirSync(join(dir, at), { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? files(dir, join(at, e.name)) : [join(at, e.name).split("\\").join("/")],
  );
}

/** The anchors of `html`: each one's `data-link` and `href`. */
function links(html: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of html.matchAll(/<a\b[^>]*>/g)) {
    const tag = m[0];
    const name = /data-link="([^"]+)"/.exec(tag)?.[1];
    const href = /href="([^"]+)"/.exec(tag)?.[1];
    if (name !== undefined && href !== undefined) out[name] = href;
  }
  return out;
}

describe("the landing site's build", () => {
  for (const env of ["dev", "prod"] as const) {
    it(`is a static page with ${env}'s links`, async () => {
      const out = await built(env);
      const t = targetsFor(env, JSON.parse(readFileSync(join(root, `../../../../deploy/env/${env}.json`), "utf8")));
      const html = readFileSync(join(out, "index.html"), "utf8");
      expect(links(html)).toEqual({
        try: t.tryIt,
        launch: t.app,
        ...Object.fromEntries(t.downloads.flatMap((d) => [d.id, `list-${d.id}`].map((link) => [link, d.href]))),
        "list-all": t.allDownloads,
        source: t.source,
        licence: t.licence,
        notice: "NOTICE.txt",
        notices: "THIRD-PARTY-NOTICES.txt",
        author: t.author,
        vote: t.vote,
        roadmap: t.roadmap,
        dct3: t.dct3,
        "dct3-author": t.dct3Author,
      });
      expect(html).toContain(`<title>${WORDS.title}</title>`);
      expect(html).toContain(WORDS.tryIt);
      // the page and what it loads: one stylesheet, its fonts, the mark — no script but the access link's page's, which
      // is under `pass/` alone, and ngfxe's schemas under `schemas/` (their tests below)
      const all = files(out).sort();
      const site = all.filter((f) => !f.startsWith("pass/") && !f.startsWith("schemas/"));
      // and the licence and the notices beside it (the kit's build/notices.ts)
      expect(site.filter((f) => !f.startsWith("assets/"))).toEqual([
        "LICENSE.txt",
        "NOTICE.txt",
        "THIRD-PARTY-NOTICES.txt",
        "apple-touch-icon.png",
        "favicon.svg",
        "index.html",
        "preview.png",
        "robots.txt",
        "sitemap.xml",
      ]);
      // a search engine let in and led to the one page, at the environment's own address
      const robots = readFileSync(join(out, "robots.txt"), "utf8");
      expect(robots).toBe(`User-agent: *\nAllow: /\n\nSitemap: ${t.site}sitemap.xml\n`);
      const map = readFileSync(join(out, "sitemap.xml"), "utf8");
      expect([...map.matchAll(/<loc>([^<]*)<\/loc>/g)].map((m) => m[1])).toEqual([t.site]);
      expect(html).toContain(`<link rel="canonical" href="${t.site}"/>`);
      expect(site.filter((f) => f.endsWith(".css"))).toHaveLength(1);
      expect(site.some((f) => f.endsWith(".woff2"))).toBe(true);
      expect(site.filter((f) => /\.(m?js|wasm)$/.test(f))).toEqual([]);
      expect(html).not.toMatch(/<script/i);
      // the site's policy allows no inline style: no style element, no style attribute (the phone's outline is drawn
      // by the page's stylesheet), and the page stays light with the outline in it
      expect(html).not.toMatch(/<style|\sstyle=/i);
      expect(html).toContain("data-outline");
      // a landing page's words and buttons at their full size on every device: the comfortable density
      expect(html).toMatch(/<html[^>]*\sdata-density="comfortable"/);
      // dark whatever the system's, as every ngfxe page is where no other mode was chosen (a page with no script has
      // no choice to read): its mode and its colour scheme dark alone
      expect(html).toMatch(/<html[^>]*\sdata-mode="dark"/);
      expect(html).toContain('<meta name="color-scheme" content="dark" />');
      // light with the outline in it, and the downloads twice, as buttons and in their list
      expect(html.length).toBeLessThan(38_000);
      // nothing fetched from another site: every address the page and its stylesheet load is its own folder's
      const css = site.filter((f) => f.endsWith(".css")).map((f) => readFileSync(join(out, f), "utf8"));
      // (a link is followed by a person, not loaded: the anchors are left out; the page's own address is said, not loaded)
      for (const text of [html.replace(/<a\b[^>]*>|<link rel="canonical"[^>]*>/g, ""), ...css]) {
        const loads = [...text.matchAll(/(?:src|href)="([^"]+)"|url\(([^)]+)\)/g)].map((m) =>
          (m[1] ?? m[2] ?? "").replace(/^["']|["']$/g, ""),
        );
        expect(loads.length).toBeGreaterThan(0);
        for (const u of loads) expect(u, `${env}: ${u}`).not.toMatch(/^(https?:)?\/\//);
      }
      expect(html).not.toMatch(/cookie/i);
      // the Android app's way in on a finger's device alone, and never on iOS, which Chrome cannot stand in for
      expect(css.join("")).toMatch(/@media \(pointer: ?coarse\) and \(hover: ?none\)/);
      expect(css.join("")).toMatch(/@supports not \(-webkit-touch-callout: ?none\)/);
      // the downloads' list stands at its button where the browser can place it, above it or in the middle where there
      // is no room below: the build's stylesheet keeps each part
      expect(css.join("")).toMatch(/anchor-name: ?--download/);
      expect(css.join("")).toMatch(/position-anchor: ?--download/);
      expect(css.join("")).toMatch(/position-area: ?bottom span-all/);
      expect(css.join("")).toMatch(/position-try-fallbacks: ?flip-block, ?--download-middle/);
      expect(css.join("")).toMatch(/@position-try --download-middle ?\{/);
    });

    it(`serves ngfxe's schemas in ${env}'s build, each byte for byte where its $id says`, async () => {
      const out = await built(env);
      const names = readdirSync(SCHEMAS)
        .filter((f) => f.endsWith(".schema.json"))
        .sort();
      expect(names).toEqual([
        "ngfxe.assets.attribution-1.schema.json",
        "ngfxe.device-content.app-1.schema.json",
        "ngfxe.device-content.cover-1.schema.json",
        "ngfxe.files.entry-1.schema.json",
        "ngfxe.registry-1.schema.json",
        "ngfxe.skin-5.schema.json",
        "ngfxe.skins.fit-list-1.schema.json",
        "ngfxe.sounds-1.schema.json",
        "ngfxe.test-media-1.schema.json",
      ]);
      // the schemas alone: never the examples beside them
      expect(files(out).filter((f) => f.startsWith("schemas/"))).toEqual(names.map((n) => `schemas/${n}`));
      // each at its identity: the production site's address, `/schemas/<file>`
      const prod = JSON.parse(readFileSync(join(root, "../../../../deploy/env/prod.json"), "utf8")) as { site: string };
      for (const n of names) {
        const served = readFileSync(join(out, "schemas", n));
        expect(served.equals(readFileSync(join(SCHEMAS, n))), `${n}: byte for byte`).toBe(true);
        expect((JSON.parse(served.toString("utf8")) as { $id: unknown }).$id).toBe(`${prod.site}/schemas/${n}`);
      }
    });
  }

  it("serves dev's access link's page, the app's, under pass/ beside the landing (dev is gated)", async () => {
    const env = "dev";
    const out = await built(env);
    const file: unknown = JSON.parse(readFileSync(join(root, `../../../../deploy/env/${env}.json`), "utf8"));
    expect(
      files(out)
        .filter((f) => f.startsWith("pass/"))
        .sort(),
    ).toEqual(["pass/gate.json", "pass/index.html", "pass/pass.css", "pass/pass.js"]);
    // the gate as the app's build writes it: the cookie, its domain and lifetime of the environment's file
    const gate = readFileSync(join(out, "pass/gate.json"), "utf8");
    expect(gate).toBe(gateJson(env, file));
    const g = (file as { gate: { cookie: string; domain: string; days: number } }).gate;
    expect(JSON.parse(gate)).toEqual({ schema: "ngfxe.gate/1", env, ...g });
    // the site's policy: no inline style or script; the page loads its own two files, under /pass/
    const page = readFileSync(join(out, "pass/index.html"), "utf8");
    expect(page).not.toMatch(/<style/i);
    expect(page).not.toMatch(/<script(?![^>]*\bsrc=)/i);
    const loads = [...page.matchAll(/(?:src|href)="([^"]+)"/g)].map((m) => m[1]);
    expect(loads.sort()).toEqual(["../pass/pass.js", "./pass.css"]);
    // the app's page: it reads the gate beside it and goes on to the folder above it, the landing
    const script = readFileSync(join(out, "pass/pass.js"), "utf8");
    expect(script).toContain("gate.json");
    expect(script).toContain("../");
  });

  it("has no access link's page where the environment is public (prod, the release)", async () => {
    const file = JSON.parse(readFileSync(join(root, "../../../../deploy/env/prod.json"), "utf8")) as {
      public?: boolean;
      gate?: unknown;
    };
    expect([file.public, file.gate]).toEqual([true, null]);
    const out = await built("prod");
    expect(files(out)).toContain("index.html");
    expect(files(out).some((f) => f.startsWith("pass/"))).toBe(false);
  });

  it("has no access link's page where the environment is ungated (local)", async () => {
    // local is the build's default environment (Vite takes no mode named `local`): no mode, no NGFXE_ENV
    const out = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-site-local-"));
    made.push(out);
    const was = process.env.NGFXE_ENV;
    delete process.env.NGFXE_ENV;
    try {
      await build({ root, configFile: join(root, "vite.config.ts"), logLevel: "error", build: { outDir: out } });
    } finally {
      if (was !== undefined) process.env.NGFXE_ENV = was;
    }
    expect(files(out)).toContain("index.html");
    expect(files(out).some((f) => f.startsWith("pass/"))).toBe(false);
    // and with no address of its own, nothing for a search engine
    expect(files(out).filter((f) => /^(robots\.txt|sitemap\.xml)$/.test(f))).toEqual([]);
  });
});

describe("the schemas the site serves", () => {
  it("are the folder's schema files, each where its $id says, and a schema whose $id names another place is refused", () => {
    const dir = mkdtempSync(join(process.env.NGFXE_TEST_TMP ?? tmpdir(), "ngfxe-site-schemas-"));
    made.push(dir);
    const schema = (id: string) =>
      `{\n  "$schema": "https://json-schema.org/draft/2020-12/schema",\n  "$id": "${id}"\n}\n`;
    writeFileSync(join(dir, "zz.thing-1.schema.json"), schema("https://ngfxe.com/schemas/zz.thing-1.schema.json"));
    // an example beside them is no schema of the site's
    mkdirSync(join(dir, "examples"));
    writeFileSync(join(dir, "examples", "thing.json"), "{}\n");
    expect(publishedSchemas(dir)).toEqual(["zz.thing-1.schema.json"]);
    writeFileSync(join(dir, "zz.other-1.schema.json"), schema("https://ngfxe.com/elsewhere/zz.other-1.schema.json"));
    expect(() => publishedSchemas(dir)).toThrow(
      /zz\.other-1\.schema\.json: its \$id .* is not where the site serves it/,
    );
  });
});

describe("the access link's page, built for the site", () => {
  it("writes gate.json as the app's build does, and none for an ungated environment", () => {
    const file = { gate: { cookie: "__Secure-ngfxe_code_dev", domain: "ngfxe.com", days: 90 } };
    expect(gateJson("dev", file)).toBe(
      '{\n  "schema": "ngfxe.gate/1",\n  "env": "dev",\n  "cookie": "__Secure-ngfxe_code_dev",\n  "domain": "ngfxe.com",\n  "days": 90\n}\n',
    );
    expect(gateJson("local", {})).toBeNull();
    expect(gateJson("local", { gate: null })).toBeNull();
  });

  it("moves its one inline stylesheet into pass.css, and refuses a page with none or two", () => {
    const { html, css } = styleApart("<head><style> a { b: c } </style></head>");
    expect(html).toBe('<head><link rel="stylesheet" href="./pass.css" /></head>');
    expect(css).toBe("a { b: c }\n");
    expect(() => styleApart("<head></head>")).toThrow(/one <style> block/);
    expect(() => styleApart("<style></style><style></style>")).toThrow(/one <style> block/);
  });
});
