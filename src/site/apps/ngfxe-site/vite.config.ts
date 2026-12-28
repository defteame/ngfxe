// SPDX-License-Identifier: MPL-2.0
/// <reference types="vitest/config" />
// The landing site's build (Vite) and unit tests (Vitest). `npm run build -w ngfxe-site` writes `dist/`: one static
// page, its stylesheet (the UI kit's, Geist self-hosted) and the app's mark as its icons, with no script but the
// access link's page's.
//
// - The page is rendered at build time for one environment (`src/targets.ts`), whose file (`deploy/env/<env>.json`)
//   says where the app is: React renders `src/render.tsx` once, through a Vite server for the build's time, into
//   `index.html`. The dev server renders it on each load.
// - The mark is the app's (`public/favicon.svg`, `apple-touch-icon.png`), copied beside the page.
// - Where the environment is gated, the app's access link page (its `pass/`) is built under `/pass/`:
//   `https://<site>/pass/#<code>` keeps the code as the app's link does and goes on to the landing. It is the site's
//   one page with a script, and the gate lets `/pass/` alone through without the code.
// - ngfxe's schemas (the repository's `schemas/*.schema.json`: the registry's index and a skin's manifest, not the
//   examples) are copied unchanged under `schemas/`, where each `$id` (`https://ngfxe.com/schemas/<file>`) says the
//   site serves it; a schema whose `$id` names another place fails the build.
// - For search engines, where the environment says where the site is: `robots.txt`, which lets every one in and names
//   `sitemap.xml`, the site's one page.
import { readdirSync, readFileSync } from "node:fs";
import type { ServerResponse } from "node:http";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { build as viteBuild, createServer, defineConfig, type Plugin, type ViteDevServer } from "vite";

import { notices } from "../../../shared/libs/ui/ngfxe-ui-kit/build/notices.ts";
import { themes } from "../../../shared/libs/ui/ngfxe-ui-tokens/src/vite.ts";
import { envOf, targetsFor, type Targets } from "./src/targets.ts";

const root = fileURLToPath(new URL(".", import.meta.url));
/** The environments' files. */
const ENV_DIR = fileURLToPath(new URL("../../../../deploy/env/", import.meta.url));
/** The app's mark: its page's icons. */
const MARK_DIR = fileURLToPath(new URL("../../../emulator/apps/ngfxe-app-ui/public/", import.meta.url));
const MARKS: Record<string, string> = { "favicon.svg": "image/svg+xml", "apple-touch-icon.png": "image/png" };
/** The app's folder: its access link page, `pass/index.html` and `src/pass/`. */
const APP_DIR = fileURLToPath(new URL("../../../emulator/apps/ngfxe-app-ui/", import.meta.url));
/** `pass/gate.json`'s schema, as the app's build writes it (`ngfxe_app_model::env::Gate::json`). */
const GATE_SCHEMA = "ngfxe.gate/1";
/** ngfxe's schemas: the repository's `schemas/`. */
const SCHEMA_DIR = fileURLToPath(new URL("../../../../schemas/", import.meta.url));

/** The schemas the site serves: each `*.schema.json` of `dir`, by name. Its `$id`'s path must be where it is served,
 *  `/schemas/<file>`, or the build refuses it. */
export function publishedSchemas(dir: string = SCHEMA_DIR): string[] {
  const names = readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isFile() && e.name.endsWith(".schema.json"))
    .map((e) => e.name)
    .sort();
  for (const name of names) {
    const id: unknown = (JSON.parse(readFileSync(join(dir, name), "utf8")) as { $id?: unknown }).$id;
    let path: string | null;
    try {
      path = typeof id === "string" ? new URL(id).pathname : null;
    } catch {
      path = null; // not an address
    }
    if (path !== `/schemas/${name}`) {
      throw new Error(
        `schemas/${name}: its $id (${JSON.stringify(id)}) is not where the site serves it, /schemas/${name}`,
      );
    }
  }
  return names;
}

/** `pass/gate.json`'s text for `env`'s file, as the app's build writes it, or null where the environment is ungated. */
export function gateJson(env: string, file: unknown): string | null {
  const g = (file as { gate?: { cookie: string; domain: string; days: number } | null }).gate;
  if (g === undefined || g === null) return null;
  const v = { schema: GATE_SCHEMA, env, cookie: g.cookie, domain: g.domain, days: g.days };
  return `${JSON.stringify(v, null, 2)}\n`;
}

/** Moves the page's one inline stylesheet into `pass/pass.css` (the site's policy allows no inline style); returns the
 *  page and the sheet. */
export function styleApart(html: string): { html: string; css: string } {
  const blocks = [...html.matchAll(/<style>([\s\S]*?)<\/style>/g)];
  if (blocks.length !== 1 || blocks[0] === undefined) {
    throw new Error(`pass/index.html: one <style> block expected, ${blocks.length} found`);
  }
  const [whole, css] = [blocks[0][0], blocks[0][1] ?? ""];
  return { html: html.replace(whole, '<link rel="stylesheet" href="./pass.css" />'), css: `${css.trim()}\n` };
}

/** The access link page beside the landing: the app's page built here, with its script, stylesheet and
 *  `pass/gate.json` under `pass/` where `env` is gated; nothing where it is not. */
function pass(env: string, file: unknown): Plugin {
  return {
    name: "ngfxe-site-pass",
    apply: "build",
    async generateBundle() {
      const gate = gateJson(env, file);
      if (gate === null) return;
      const built = await viteBuild({
        root: APP_DIR,
        configFile: false,
        logLevel: "error",
        base: "./",
        build: {
          write: false,
          target: "es2023",
          sourcemap: false,
          modulePreload: { polyfill: false },
          rollupOptions: {
            input: join(APP_DIR, "pass/index.html"),
            output: {
              entryFileNames: "pass/pass.js",
              chunkFileNames: "pass/[name].js",
              assetFileNames: "pass/[name][extname]",
            },
          },
        },
      });
      const outputs = (Array.isArray(built) ? built : [built]).flatMap((b) => ("output" in b ? b.output : []));
      let page = false;
      for (const o of outputs) {
        if (o.type === "chunk") {
          this.emitFile({ type: "asset", fileName: o.fileName, source: o.code });
        } else if (o.fileName === "pass/index.html") {
          const { html, css } = styleApart(String(o.source));
          this.emitFile({ type: "asset", fileName: "pass/index.html", source: html });
          this.emitFile({ type: "asset", fileName: "pass/pass.css", source: css });
          page = true;
        } else {
          this.emitFile({ type: "asset", fileName: o.fileName, source: o.source });
        }
      }
      if (!page) throw new Error("the access link's page: the app's pass/index.html built nothing");
      this.emitFile({ type: "asset", fileName: "pass/gate.json", source: gate });
    },
  };
}

/** The app's mark beside the page: emitted into the build, served by the dev server. */
function mark(): Plugin {
  return {
    name: "ngfxe-site-mark",
    configureServer(server) {
      server.middlewares.use((req, res: ServerResponse, next) => {
        const name = (req.url ?? "").split("?")[0]?.replace(/^\//, "") ?? "";
        const type = MARKS[name];
        if (type === undefined) {
          next();
          return;
        }
        res.setHeader("Content-Type", type);
        res.end(readFileSync(join(MARK_DIR, name)));
      });
    },
    generateBundle() {
      for (const name of Object.keys(MARKS)) {
        this.emitFile({ type: "asset", fileName: name, source: readFileSync(join(MARK_DIR, name)) });
      }
    },
  };
}

/** ngfxe's schemas under `schemas/`: emitted into the build unchanged, served by the dev server with the types the
 *  site's `_headers` give them. */
function schemas(): Plugin {
  const names = publishedSchemas();
  return {
    name: "ngfxe-site-schemas",
    configureServer(server) {
      server.middlewares.use((req, res: ServerResponse, next) => {
        const path = (req.url ?? "").split("?")[0] ?? "";
        const name = path.startsWith("/schemas/") ? path.slice("/schemas/".length) : "";
        if (!names.includes(name)) {
          next();
          return;
        }
        res.setHeader("Content-Type", "application/schema+json");
        res.end(readFileSync(join(SCHEMA_DIR, name)));
      });
    },
    generateBundle() {
      for (const name of names) {
        this.emitFile({ type: "asset", fileName: `schemas/${name}`, source: readFileSync(join(SCHEMA_DIR, name)) });
      }
    },
  };
}

/** `robots.txt` and `sitemap.xml` for the site at `site` (its origin, ending in a slash). */
export function searchFiles(site: string): Record<string, string> {
  return {
    "robots.txt": `User-agent: *\nAllow: /\n\nSitemap: ${new URL("sitemap.xml", site).href}\n`,
    "sitemap.xml": [
      '<?xml version="1.0" encoding="UTF-8"?>',
      '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
      `  <url><loc>${site}</loc></url>`,
      "</urlset>",
      "",
    ].join("\n"),
  };
}

/** The search engines' files beside the page; none for a site with no address of its own (`local`). */
function search(site: string | null): Plugin {
  return {
    name: "ngfxe-site-search",
    generateBundle() {
      if (site === null) return;
      for (const [fileName, source] of Object.entries(searchFiles(site))) {
        this.emitFile({ type: "asset", fileName, source });
      }
    },
  };
}

/** A Vite server to render the page in Node during the build. */
function renderer(): Promise<ViteDevServer> {
  return createServer({
    root,
    configFile: false,
    logLevel: "error",
    appType: "custom",
    plugins: [react()],
    server: { middlewareMode: true, hmr: false, ws: false },
    // the kit's components and the core's client are their TypeScript sources
    ssr: { noExternal: ["@ngfxe/ui-kit", "@ngfxe/core"] },
    optimizeDeps: { noDiscovery: true, include: [] },
  });
}

/** The page rendered into `index.html`: its head's lines and its body (`src/render.tsx`). */
function prerender(targets: Targets): Plugin {
  return {
    name: "ngfxe-site-render",
    transformIndexHtml: {
      order: "post",
      async handler(html, ctx) {
        const server = ctx.server ?? (await renderer());
        try {
          const { renderPage } = (await server.ssrLoadModule("/src/render.tsx")) as typeof import("./src/render.tsx");
          const { head, page } = renderPage(targets);
          if (!html.includes("<!--ngfxe:head-->") || !html.includes("<!--ngfxe:page-->")) {
            throw new Error("index.html: its <!--ngfxe:head--> and <!--ngfxe:page--> are where the page goes");
          }
          return html.replace("<!--ngfxe:head-->", head).replace("<!--ngfxe:page-->", page);
        } finally {
          if (!ctx.server) await server.close();
        }
      },
    },
  };
}

export default defineConfig(({ mode }) => {
  const env = envOf(mode, process.env.NGFXE_ENV);
  const file: unknown = JSON.parse(readFileSync(join(ENV_DIR, `${env}.json`), "utf8"));
  const targets = targetsFor(env, file);
  return {
    base: "./",
    // Tailwind CSS v4 over the shared UI kit's styles (`src/styles.css`); React for the page's rendering and the tests
    plugins: [
      react(),
      tailwindcss(),
      mark(),
      schemas(),
      search(targets.site),
      prerender(targets),
      pass(env, file),
      notices("ngfxe's site", ["src/site/apps/ngfxe-site"]),
      // a development build's other themes and the loader, which takes the theme the app on this origin keeps (the
      // page has no menu); a release's page has neither
      themes(),
    ],
    build: {
      target: "es2023",
      outDir: "dist",
      emptyOutDir: true,
      sourcemap: false,
      // every asset (the fonts) a file: no `data:` URL
      assetsInlineLimit: 0,
      reportCompressedSize: false,
      modulePreload: { polyfill: false },
    },
    server: { strictPort: true, port: 5175, host: "127.0.0.1" },
    preview: { strictPort: true, port: 4175, host: "127.0.0.1" },
    test: {
      environment: "happy-dom",
      setupFiles: ["./src/test/setup.ts"],
      include: ["src/**/*.test.{ts,tsx}"],
      restoreMocks: true,
      // the build test runs Vite twice (one build per environment)
      testTimeout: 120000,
      hookTimeout: 30000,
    },
  };
});
