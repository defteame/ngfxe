// SPDX-License-Identifier: MPL-2.0
// The page tests' window: Testing Library's matchers, a clean page after each test, no network (a fetch no test answers
// is a 404 at once), a desktop's media (1440 × 900 with a mouse that hovers) and the theme's tokens.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// the theme's stylesheet as the page has it (Vitest leaves a CSS import empty)
const sheet = document.createElement("style");
sheet.textContent = readFileSync(createRequire(import.meta.url).resolve("@ngfxe/theme-default/theme.css"), "utf8");
document.head.append(sheet);

// a desktop's window: happy-dom answers the media queries from its size, with a mouse that hovers (no touch points)
(
  window as unknown as { happyDOM: { setViewport: (v: { width: number; height: number }) => void } }
).happyDOM.setViewport({ width: 1440, height: 900 });

globalThis.fetch = () => Promise.resolve(new Response(null, { status: 404 }));

afterEach(() => {
  cleanup();
});
