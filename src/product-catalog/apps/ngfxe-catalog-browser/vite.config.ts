// SPDX-License-Identifier: MPL-2.0
// The page build (Vite) and the unit tests (Vitest). The build is a static site in `dist/` that `server/main.ts`
// serves, with no inline script and nothing from another origin (the server's CSP allows neither), its notices beside
// it (`THIRD-PARTY-NOTICES.txt`, `LICENSE.txt`, `NOTICE.txt`). Monolith alone: no other theme is built. `npm run dev`
// runs Vite as the server's middleware (`--dev`), so the page and the data share one port.
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { configDefaults } from "vitest/config";

import { notices } from "../../../shared/libs/ui/ngfxe-ui-kit/build/notices.ts";

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    notices("ngfxe's product catalog browser", ["src/product-catalog/apps/ngfxe-catalog-browser"]),
  ],
  build: {
    target: "es2023",
    outDir: "dist",
    emptyOutDir: true,
    sourcemap: false,
    // every asset a separate file: the CSP allows no `data:` font
    assetsInlineLimit: 0,
    reportCompressedSize: false,
    modulePreload: { polyfill: false },
    // one bundle (React, the kit and the app: about 820 kB, 240 kB compressed); a page served locally gains nothing
    // from splitting it
    chunkSizeWarningLimit: 900,
    // the chunks' sources, for a size check
    manifest: true,
  },
  test: {
    restoreMocks: true,
    // a test's own waits are short; the long budget covers a busy machine (a test that types a query, a letter at a
    // time, took 4 s on a free one and over 30 s on a busy one)
    testTimeout: 120000,
    hookTimeout: 120000,
    projects: [
      {
        extends: true,
        test: {
          name: "node",
          environment: "node",
          include: ["server/**/*.test.ts", "src/model/**/*.test.ts", "test/**/*.test.ts", "scripts/**/*.test.{ts,mjs}"],
        },
      },
      {
        extends: true,
        test: {
          name: "page",
          environment: "happy-dom",
          setupFiles: ["./src/test/setup.ts"],
          include: ["src/**/*.test.{ts,tsx}"],
          exclude: [...configDefaults.exclude, "src/model/**"],
        },
      },
    ],
  },
});
