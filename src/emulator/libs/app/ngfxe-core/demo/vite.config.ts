// SPDX-License-Identifier: MPL-2.0
// The demo's build (`npm run build`: `vite build demo`, into ../dist, which `cargo xtask web` serves at /core/):
// relative asset URLs (the page is served below the build's root, beside the web app), and workers — the core's, the
// sound's worklet — bundled as ES modules (the core's bootstrap awaits the module at its top level). An app over
// @ngfxe/core needs the same two settings. The dev server sends cross-origin isolation's headers, as the app's servers
// do.
import { defineConfig } from "vite";

import { notices } from "../../../../../shared/libs/ui/ngfxe-ui-kit/build/notices.ts";

const isolated = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cross-Origin-Resource-Policy": "same-origin",
};

export default defineConfig({
  base: "./",
  // the page's notices beside it (the npm packages'; `cargo xtask web` adds its modules' crates)
  plugins: [notices("@ngfxe/core's demo", ["src/emulator/libs/app/ngfxe-core"])],
  server: { headers: isolated },
  preview: { headers: isolated },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: "es2022",
  },
  worker: {
    format: "es",
  },
});
