// SPDX-License-Identifier: MPL-2.0
/// <reference types="vitest/config" />
// The app's build (Vite) and unit tests (Vitest).
// - A static site with relative URLs (`base: "./"`), so any static host serves it from any folder, and no inline
//   script (the site's CSP: `script-src 'self' 'wasm-unsafe-eval'`, `ngfxe_site_policy::CSP`).
// - The built-in key map is the app model's (`ngfxe-app-model`'s `keymaps/keymap.ini` and `keymap-web.ini`, bundled
//   as text); the dev server and the tests may read that folder.
// - The dev server and `vite preview` send the site's headers (`site-policy.json`, generated from `ngfxe_site_policy`,
//   which also renders the hosted site's `_headers` and the local stack's nginx), so LLE mode's workers share memory
//   there too. The dev server omits the CSP, which its own client, an inline script, would fail.
// - The whole build as the hosted site serves it (`/app/` and `/studio/` on one origin) is the root's `npm run preview`
//   (`preview.config.mjs`).
// - Also built: *Try it*'s pages (`try/<id>/` for each phone, `src/model/library/tryPhones.ts`), the manifest and icons
//   (`public/`), the service worker `sw.js` beside the page with the build's files and version (`src/sw/sw.ts`, a
//   classic script: `pwa` below), and the themes (the default alone in a release build, every theme in a development
//   build: `NGFXE_UI_THEMES`, `@ngfxe/ui-tokens/vite`).
// - Put into the page: the sum of each built-in skin package laid beside it (`build/skins.ts`).
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, searchForWorkspaceRoot, type Plugin } from "vite";

import { notices } from "../../../shared/libs/ui/ngfxe-ui-kit/build/notices.ts";
import { themes } from "../../../shared/libs/ui/ngfxe-ui-tokens/src/vite.ts";
import { diag } from "./build/diag.ts";
import { skinSums } from "./build/skins.ts";
import { tryPage, tryTable, type TryModel } from "./src/model/library/tryPhones.ts";
import {
  BUILD_PLACEHOLDER,
  describeBuild,
  PASS_DIR,
  scriptName,
  unsummed,
  WORKER_FILE,
  type BuildFile,
} from "./src/model/pwa/build.ts";

const keymaps = fileURLToPath(new URL("../../libs/app/ngfxe-app-model/keymaps", import.meta.url));

/** The site's header policy (`gen ts`: `ngfxe_site_policy`'s `base_headers` and `CSP`). */
const policy = JSON.parse(
  readFileSync(
    new URL("../../../shared/libs/host/ngfxe-host-web/src/generated/site-policy.json", import.meta.url),
    "utf8",
  ),
) as { csp: string; headers: Record<string, string> };

/** The tables `gen ts` writes for the web core: the phones it runs (`firmware.json`), and each family's whose modules a
 *  page loads only for it (`firmware-<family>.json`). */
const GENERATED = fileURLToPath(new URL("../../libs/app/ngfxe-core/src/generated", import.meta.url));

/** The name of a table of phones among them, with its family's. */
const FIRMWARE_TABLE = /^firmware(?:-([a-z0-9-]+))?\.json$/;

/** *Try it*'s pages in the build: `try/<id>/index.html` for each phone of the tables, each sending the browser on to the
 *  app with `?try=<id>` (a static host answers `/try/<id>` with that folder's page). */
function tryPages(): Plugin {
  return {
    name: "ngfxe-try-pages",
    apply: "build",
    generateBundle() {
      const models = readdirSync(GENERATED)
        .filter((n) => FIRMWARE_TABLE.test(n))
        .flatMap((n) => (JSON.parse(readFileSync(join(GENERATED, n), "utf8")) as { models: TryModel[] }).models);
      for (const id of Object.keys(tryTable(models)))
        this.emitFile({ type: "asset", fileName: `try/${id}/index.html`, source: tryPage(id) });
    },
  };
}

/** The page's static files, copied beside it as they are: its icons and its manifest. */
const PUBLIC_DIR = fileURLToPath(new URL("public", import.meta.url));

/** The families whose modules a page loads only for them (`@ngfxe/core`'s `families.ts`), by their generated tables
 *  (`firmware-<family>.json`): the service worker keeps their files on use, never at install. */
const FAMILIES: string[] = readdirSync(GENERATED)
  .map((n) => FIRMWARE_TABLE.exec(n)?.[1])
  .filter((f): f is string => f !== undefined);

/** The worker's placeholder as the bundle writes it: a string in quotes of any kind (the minifier's are backticks). */
const QUOTED_PLACEHOLDER = new RegExp(`(["'\`])${BUILD_PLACEHOLDER}\\1`, "g");

/** Keeps the access link's page to its folder: the page (`pass/index.html`) and everything it loads at any depth (its
 *  scripts' static and dynamic imports, the stylesheets and assets they bring, Vite's `importedCss` and
 *  `importedAssets`, and what a stylesheet or the page names: `url(…)`, `src`, `href`) are emitted under `pass/`. A
 *  file of the app's `assets/` would be refused by the hosted site's gate to a browser without the access code, and the
 *  page would not run. One outside is a build error naming it and the chain that led to it. */
function passAlone(): Plugin {
  /** What a page or a stylesheet loads: the `src` or `href` of an element that loads (a script, a link, an image, a
   *  medium, a frame) and the `url(…)`s of its styles; no link a person follows, no fragment, no `data:`. */
  const named = (text: string): string[] =>
    [
      ...text.matchAll(
        /<(?:script|link|img|source|track|iframe|video|audio|embed|object|image|use)\b[^>]*?\s(?:src|href|data)\s*=\s*["']([^"']+)["']|url\(\s*["']?([^"')]+)["']?\s*\)/gi,
      ),
    ]
      .map((m) => (m[1] ?? m[2] ?? "").trim())
      .filter((u) => u !== "" && !u.startsWith("#") && !u.startsWith("data:"));
  /** A name as the bundle keys it, read from the file `from` (relative to it; a URL of another origin kept whole). */
  const resolved = (u: string, from: string): string => {
    if (/^[a-z][a-z0-9+.-]*:|^\/\//i.test(u)) return u;
    return new URL(u, `https://page.invalid/${from}`).pathname.slice(1);
  };
  return {
    name: "ngfxe-pass-alone",
    apply: "build",
    enforce: "post",
    generateBundle: {
      order: "post",
      handler(_, bundle) {
        const start = `${PASS_DIR}index.html`;
        if (bundle[start]?.type !== "asset") throw new Error(`the build has no ${start}`);
        const seen = new Set<string>();
        const walk = (name: string, chain: readonly string[]): void => {
          const path = [...chain, name];
          if (!name.startsWith(PASS_DIR))
            throw new Error(
              `the access link's page loads ${name}, outside ${PASS_DIR} (${path.join(" → ")}): the hosted site's ` +
                `gate refuses it to a browser without the code, and the page would not run`,
            );
          if (seen.has(name)) return;
          seen.add(name);
          const o = bundle[name];
          if (o === undefined) return;
          if (o.type === "chunk") {
            const meta = (o as { viteMetadata?: { importedCss?: Set<string>; importedAssets?: Set<string> } })
              .viteMetadata;
            for (const i of [
              ...o.imports,
              ...o.dynamicImports,
              ...(meta?.importedCss ?? []),
              ...(meta?.importedAssets ?? []),
            ])
              walk(i, path);
          } else if (/\.(?:html|css)$/.test(name)) {
            const text = typeof o.source === "string" ? o.source : new TextDecoder().decode(o.source);
            for (const u of named(text)) walk(resolved(u, name), path);
          }
        };
        walk(start, []);
        if (!seen.has(`${PASS_DIR}pass.js`)) throw new Error(`${start} does not load ${PASS_DIR}pass.js`);
      },
    },
  };
}

/** The installable page's service worker (`src/sw/sw.ts`, a build entry emitted as `sw.js`): once the bundle is made,
 *  the build's description (`src/model/pwa/build.ts`: its version, the files kept) replaces the worker's placeholder. A
 *  worker with an import or an export left in it (a classic script has none), or without the placeholder exactly once,
 *  is a build error; so is a file the worker keeps, or a script another one imports, whose name carries no sum of its
 *  bytes (`unsummed`): the worker of the build before would answer the new page with its own copy. */
function pwa(): Plugin {
  return {
    name: "ngfxe-pwa",
    apply: "build",
    enforce: "post",
    generateBundle: {
      order: "post",
      handler(_options, bundle) {
        const sw = bundle[WORKER_FILE];
        if (sw?.type !== "chunk") throw new Error(`the build has no ${WORKER_FILE}`);
        if (/^\s*(?:import|export)\b/m.test(sw.code) || /\bimport\s*\(/.test(sw.code))
          throw new Error(`${WORKER_FILE}: an import or an export is left in it, where a classic script has none`);
        const files: BuildFile[] = Object.values(bundle)
          .filter((o) => o.fileName !== WORKER_FILE)
          .map((o) =>
            o.type === "chunk"
              ? { name: o.fileName, bytes: o.code, summed: o.preliminaryFileName !== o.fileName }
              : { name: o.fileName, bytes: o.source },
          );
        for (const name of readdirSync(PUBLIC_DIR)) files.push({ name, bytes: readFileSync(join(PUBLIC_DIR, name)) });
        if (!files.some((f) => f.name === "index.html")) throw new Error(`the build has no page for ${WORKER_FILE}`);
        const imported = new Set(
          Object.values(bundle).flatMap((o) => (o.type === "chunk" ? [...o.imports, ...o.dynamicImports] : [])),
        );
        const fixed = [
          ...new Set([
            ...unsummed(files, FAMILIES),
            ...files.filter((f) => f.summed === false && imported.has(f.name)).map((f) => f.name),
          ]),
        ];
        if (fixed.length > 0)
          throw new Error(
            `no sum of the bytes in the name of ${fixed.join(", ")}: the service worker of the build before would ` +
              `answer the new page with its own copy (src/model/pwa/build.ts)`,
          );
        const build = describeBuild(
          files,
          (parts) => {
            const h = createHash("sha256");
            for (const p of parts) h.update(p);
            return h.digest("hex");
          },
          FAMILIES,
        );
        const found = sw.code.match(QUOTED_PLACEHOLDER)?.length ?? 0;
        if (found !== 1) throw new Error(`${WORKER_FILE}: its placeholder found ${found} times, where once`);
        sw.code = sw.code.replace(QUOTED_PLACEHOLDER, () => JSON.stringify(JSON.stringify(build)));
      },
    },
  };
}

export default defineConfig({
  base: "./",
  define: { __NGFXE_SKIN_SUMS__: JSON.stringify(skinSums()) },
  // Tailwind CSS v4 (the app's styles, `src/styles/globals.css`); the page's notices beside it (the npm packages';
  // `cargo xtask web` adds its modules' crates); a development build's other themes beside the page, after the bundle;
  // and the diagnostics collector (`./build/diag.ts`, where its switch is on: the development shape's unless asked).
  // The worker's description lists the release's files and its code is the release's; its version is a digest of the
  // bundle's files, the page among them, and a page that carries the collector's tag differs, so there alone the
  // version differs, which the shapes check (`@ngfxe/ui-tokens`'s `test/shapes.mjs`) allows
  plugins: [
    react(),
    tailwindcss(),
    tryPages(),
    notices("ngfxe's web app", ["src/emulator/apps/ngfxe-app-ui"]),
    pwa(),
    passAlone(),
    themes(),
    diag(),
  ],
  build: {
    target: "es2023",
    outDir: "dist",
    emptyOutDir: true,
    sourcemap: false,
    // every asset its own file: no `data:` URL, which the page's CSP would have to allow for images
    assetsInlineLimit: 0,
    reportCompressedSize: false,
    modulePreload: { polyfill: false },
    // the chunks' sources, for `npm run size` (which tells the app's JavaScript from the core's)
    manifest: true,
    // the app's page and the access link's (`pass/`). Outside the hosted site's gate only `/pass/` is served, so that
    // page's script and the modules it shares with the app (`src/pass/code.ts`, the colour mode's names and the page's
    // storage: the kit's `theme-keys.ts` and `storage.ts`) are emitted there, never under `assets/` (`passAlone` holds
    // it); the firmware studio's page is its own app
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL("index.html", import.meta.url)),
        pass: fileURLToPath(new URL("pass/index.html", import.meta.url)),
        // the installable page's service worker, beside the page: its scope is the page's folder
        sw: fileURLToPath(new URL("src/sw/sw.ts", import.meta.url)),
      },
      output: {
        entryFileNames: (chunk) => scriptName(chunk.name, true),
        chunkFileNames: (chunk) => scriptName(chunk.name, false),
        codeSplitting: {
          groups: [
            {
              name: "pass-code",
              test: /[\\/]src[\\/]pass[\\/]code\.ts$|[\\/]ngfxe-ui-kit[\\/]src[\\/](?:theme-keys|storage)\.ts$/,
            },
          ],
        },
      },
    },
  },
  // the core's worker (`@ngfxe/core`, a module worker) awaits its module at its top level: an ES module, not an IIFE; the
  // workers that read a phone's files, and decode its pictures, go where the site's policy lets a script reach no network
  // (`ngfxe_site_policy`'s `ALONE_CSP`)
  worker: {
    format: "es",
    rollupOptions: {
      output: {
        entryFileNames: (chunk) => {
          const alone = /(?:^|[/])(?:(phone-files)|ngfxe-(preview)[/]src)[/]/.exec(chunk.facadeModuleId ?? "");
          return alone === null
            ? "assets/[name]-[hash].js"
            : `assets/alone/${alone[1] === undefined ? "preview" : "files"}-[hash].js`;
        },
      },
    },
  },
  css: {
    modules: { localsConvention: "camelCaseOnly" },
  },
  server: {
    strictPort: true,
    port: 5173,
    fs: { allow: [searchForWorkspaceRoot(fileURLToPath(new URL(".", import.meta.url))), keymaps] },
    headers: policy.headers,
  },
  preview: { headers: { ...policy.headers, "Content-Security-Policy": policy.csp } },
  test: {
    environment: "happy-dom",
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
    // the host is shared with other packages' builds and audits: a test's own waits are short, its budget is not
    // (beside 16 spinning threads a 4 s test took over 30 s); the suite's workers are half the host's threads, so it
    // does not crowd out a busy host
    testTimeout: 120000,
    hookTimeout: 120000,
    maxWorkers: "50%",
    css: { modules: { classNameStrategy: "non-scoped" } },
  },
});
