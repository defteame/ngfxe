// SPDX-License-Identifier: MPL-2.0
/// <reference types="vitest/config" />
// The firmware studio's build (Vite) and unit tests (Vitest): a static site with relative URLs (`base: "./"`), one
// page, the studio's and the engine's workers, no inline script (the site's CSP). `cargo xtask web` puts it at
// `<out>/studio/`, beside the emulator's app at `<out>/app/` on one origin. The dev server and `vite preview` send the
// site's headers (`site-policy.json`, generated from `ngfxe_site_policy`); the dev server leaves out the CSP, which
// its own inline client script would fail.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, searchForWorkspaceRoot } from "vite";

import { notices } from "../../../shared/libs/ui/ngfxe-ui-kit/build/notices.ts";
import { themes } from "../../../shared/libs/ui/ngfxe-ui-tokens/src/vite.ts";

/** The site's header policy (`gen ts`: `ngfxe_site_policy`'s `base_headers` and `CSP`). */
const policy = JSON.parse(
  readFileSync(
    new URL("../../../shared/libs/host/ngfxe-host-web/src/generated/site-policy.json", import.meta.url),
    "utf8",
  ),
) as { csp: string; headers: Record<string, string> };

export default defineConfig({
  base: "./",
  // Tailwind CSS v4 over the shared UI kit's styles (`src/styles.css`)
  // the page's notices beside it (the npm packages'; `cargo xtask web` adds its modules' crates)
  // the themes: the default alone in a release's build, every theme beside the page in a development build's
  plugins: [
    react(),
    tailwindcss(),
    notices("ngfxe's firmware studio", ["src/firmware-tools/apps/ngfxe-fw-studio-ui"]),
    themes(),
  ],
  build: {
    target: "es2023",
    outDir: "dist",
    emptyOutDir: true,
    sourcemap: false,
    assetsInlineLimit: 0,
    reportCompressedSize: false,
    modulePreload: { polyfill: false },
    // the chunks' sources, for `npm run size` (the desktop program embeds the whole build, never by this manifest)
    manifest: true,
  },
  // the studio's worker (`@ngfxe/fw-studio-client`, a module worker)
  worker: { format: "es" },
  server: {
    strictPort: true,
    port: 5174,
    fs: { allow: [searchForWorkspaceRoot(fileURLToPath(new URL(".", import.meta.url)))] },
    headers: policy.headers,
  },
  preview: { headers: { ...policy.headers, "Content-Security-Policy": policy.csp } },
  test: {
    environment: "happy-dom",
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    restoreMocks: true,
    testTimeout: 30000,
    hookTimeout: 30000,
  },
});
