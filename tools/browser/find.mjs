// SPDX-License-Identifier: MPL-2.0
// Finds the browsers the drivers start, one way for every caller: cdp.mjs (Chrome), bidi.mjs (Firefox) and the Rust
// trials, which run `node tools/browser/find.mjs chrome|firefox` (prints the path; exit 1 when there is none).
import { existsSync, readdirSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/// Each browser: the variable that names one, its folder in the Puppeteer cache, its binary inside a version folder
/// there, and where an installed one lives.
export const BROWSERS = {
  chrome: {
    variable: "NGFXE_CHROME",
    cache: "chrome",
    inCache: [
      "chrome-win64/chrome.exe",
      "chrome-linux64/chrome",
      "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
      "chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
    ],
    installed: [
      "C:/Program Files/Google/Chrome/Application/chrome.exe",
      "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
      "/usr/bin/google-chrome",
      "/usr/bin/chromium",
      "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ],
  },
  firefox: {
    variable: "NGFXE_FIREFOX",
    cache: "firefox",
    inCache: ["core/firefox.exe", "firefox/firefox", "Firefox.app/Contents/MacOS/firefox"],
    installed: [
      "C:/Program Files/Mozilla Firefox/firefox.exe",
      "C:/Program Files (x86)/Mozilla Firefox/firefox.exe",
      "/usr/bin/firefox",
      "/Applications/Firefox.app/Contents/MacOS/firefox",
    ],
  },
};

const isFile = (p) => existsSync(p) && statSync(p).isFile();

/// The browser `name` (`chrome`, `firefox`): its variable if it names a file, else the newest in the Puppeteer cache
/// (`npx @puppeteer/browsers install …`), else an installed one; null if none. `env`, `home` and `installed` are for
/// tests.
export function findBrowser(name, { env = process.env, home = homedir(), installed = undefined } = {}) {
  const b = BROWSERS[name];
  const named = env[b.variable];
  if (named && isFile(named)) {
    return named;
  }
  const cache = join(home, ".cache", "puppeteer", b.cache);
  if (existsSync(cache)) {
    for (const v of readdirSync(cache).sort().reverse()) {
      for (const exe of b.inCache) {
        const p = join(cache, v, exe);
        if (isFile(p)) {
          return p;
        }
      }
    }
  }
  return (installed ?? b.installed).find(isFile) ?? null;
}

/// Chrome for the drivers (`findBrowser("chrome")`).
export function findChrome(options = {}) {
  return findBrowser("chrome", options);
}

/// Firefox for the drivers (`findBrowser("firefox")`).
export function findFirefox(options = {}) {
  return findBrowser("firefox", options);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const name = process.argv[2];
  if (process.argv.length !== 3 || !Object.hasOwn(BROWSERS, name)) {
    console.error("usage: node tools/browser/find.mjs chrome|firefox");
    process.exit(2);
  }
  const found = findBrowser(name);
  if (found === null) {
    process.exit(1);
  }
  console.log(found);
}
