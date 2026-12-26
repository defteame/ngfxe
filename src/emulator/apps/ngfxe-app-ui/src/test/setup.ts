// SPDX-License-Identifier: MPL-2.0
// The unit tests' page: Testing Library's matchers, a clean page after each test, and no network (the page's own files,
// such as a built-in skin's skin.json, are not served here, so a fetch is answered 404 at once). The default theme's
// CSS is on the page as the app's stylesheet puts it, so what reads a token (`@ngfxe/ui-kit/tokens`: the toasts' lane,
// the bars' colour) reads the theme's, never a copy.
import "@testing-library/jest-dom/vitest";
import { cleanup, configure } from "@testing-library/react";
import { toast } from "sonner";
import { afterAll, afterEach, beforeEach } from "vitest";

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

import { invalidateTokens } from "@ngfxe/ui-kit/tokens";

/** The default theme's stylesheet, as its package gives it (the unit tests' CSS is no module: read as a file). */
const sheet = readFileSync(createRequire(import.meta.url).resolve("@ngfxe/theme-default/theme.css"), "utf8");

// what a test waits for (`findBy…`, `waitFor`) is waited for as long as a loaded host takes, and answered as soon as it
// shows (Testing Library's default second raced a busy host)
configure({ asyncUtilTimeout: 15_000 });

globalThis.fetch = () => Promise.resolve(new Response(null, { status: 404 }));

beforeEach(() => {
  // a test that wrote the page's head anew took the theme with it
  if (document.head.querySelector("style[data-theme-sheet]") === null) {
    const style = document.createElement("style");
    style.dataset.themeSheet = "";
    style.textContent = sheet;
    document.head.append(style);
    invalidateTokens();
  }
});

afterEach(() => {
  cleanup();
});

/** The page's own clock, whatever a test puts in its place. */
const later = globalThis.setTimeout;

// sonner takes a dismissed toast off its list 200 ms later, by a timer that no unmount clears: a file that showed toasts
// ends after it, or on a busy host it comes when the page is gone ("window is not defined", with every test passed)
afterAll(async () => {
  if (toast.getHistory().length > 0) await new Promise((done) => later(done, 250));
});
