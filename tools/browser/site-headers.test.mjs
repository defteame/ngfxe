// SPDX-License-Identifier: MPL-2.0
// Tests of `./site-headers.mjs` over folders the test makes and removes: a `_headers` file read, comments skipped; a
// pattern matched; a path's headers, a later pattern's winning; a site's answers given the nearest folder's
// `_headers`, the overlay's before the site's.
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";

import { headersOf, matches, readHeaders, siteHeaders } from "./site-headers.mjs";

/// A folder of the test's own holding `files` (a path relative to it: its text), given to `body`, then removed.
function withFolder(files, body) {
  const dir = mkdtempSync(join(tmpdir(), "ngfxe-site-headers-"));
  try {
    for (const [rel, text] of Object.entries(files)) {
      const f = join(dir, rel);
      mkdirSync(dirname(f), { recursive: true });
      writeFileSync(f, text);
    }
    body(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("a `_headers` file read: comments skipped, each pattern with its indented headers, in order", () => {
  const text = [
    "# the site's headers",
    "/*",
    "  Content-Security-Policy: script-src 'self'; connect-src 'self' https://registry.example",
    "\tX-Content-Type-Options: nosniff",
    "  # a comment among the headers",
    "",
    "/env.json",
    "  Cache-Control: public, max-age=0, must-revalidate",
    "",
  ].join("\r\n");
  assert.deepEqual(readHeaders(text), [
    [
      "/*",
      [
        ["Content-Security-Policy", "script-src 'self'; connect-src 'self' https://registry.example"],
        ["X-Content-Type-Options", "nosniff"],
      ],
    ],
    ["/env.json", [["Cache-Control", "public, max-age=0, must-revalidate"]]],
  ]);
});

test("a header line before any pattern, or with no name, is dropped", () => {
  assert.deepEqual(readHeaders("  X-Early: 1\n/*\n  : no name\n  no colon\n  X-Kept: 2\n"), [
    ["/*", [["X-Kept", "2"]]],
  ]);
  assert.deepEqual(readHeaders(""), []);
});

test("a pattern matches its own path, or with `*` every path under it", () => {
  assert.ok(matches("/*", "/"));
  assert.ok(matches("/*", "/assets/main.js"));
  assert.ok(matches("/pass/*", "/pass/"));
  assert.ok(matches("/pass/*", "/pass/gate.json"));
  assert.ok(!matches("/pass/*", "/pass"));
  assert.ok(matches("/env.json", "/env.json"));
  assert.ok(!matches("/env.json", "/env.json.bak"));
  assert.ok(!matches("/env.json", "/app/env.json"));
});

test("a path's headers: every matching pattern's, a later one's winning", () => {
  const rules = readHeaders(
    "/*\n  Cache-Control: no-cache\n  X-Content-Type-Options: nosniff\n/sw.js\n  Cache-Control: no-store\n" +
      "/pass/*\n  Referrer-Policy: no-referrer\n",
  );
  assert.deepEqual(headersOf(rules, "/sw.js"), { "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" });
  assert.deepEqual(headersOf(rules, "/index.html"), {
    "Cache-Control": "no-cache",
    "X-Content-Type-Options": "nosniff",
  });
  assert.deepEqual(headersOf(rules, "/pass/"), {
    "Cache-Control": "no-cache",
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "no-referrer",
  });
  assert.deepEqual(headersOf([], "/"), {});
});

const ROOT = "/*\n  X-Root: site\n";
const APP = "/*\n  X-App: site\n/env.json\n  Cache-Control: no-cache\n";

test("a site's answers: the nearest folder's `_headers`, relative to that folder", () => {
  withFolder({ _headers: ROOT, "app/_headers": APP, "app/index.html": "" }, (site) => {
    const h = siteHeaders(site);
    assert.deepEqual(h("/app/"), { "X-App": "site" });
    assert.deepEqual(h("/app"), { "X-App": "site" });
    assert.deepEqual(h("/app/env.json"), { "X-App": "site", "Cache-Control": "no-cache" });
    assert.deepEqual(h("/app/assets/main.js"), { "X-App": "site" });
  });
});

test("the root's `_headers` for a file at the top, a folder without its own and a path of no folder", () => {
  withFolder({ _headers: ROOT, "index.html": "", "app/_headers": APP, "studio/index.html": "" }, (site) => {
    const h = siteHeaders(site);
    assert.deepEqual(h("/"), { "X-Root": "site" });
    assert.deepEqual(h("/index.html"), { "X-Root": "site" });
    // the root's patterns know no `/env.json` of the app's
    assert.deepEqual(h("/env.json"), { "X-Root": "site" });
    assert.deepEqual(h("/studio/index.html"), { "X-Root": "site" });
    assert.deepEqual(h("/missing/page.html"), { "X-Root": "site" });
  });
});

test("the overlay's `_headers` before the site's, folder by folder", () => {
  withFolder(
    {
      "site/_headers": ROOT,
      "site/app/_headers": APP,
      "site/app/index.html": "",
      "site/studio/index.html": "",
      "site/docs/_headers": "/*\n  X-Docs: site\n",
      "local/_headers": "/*\n  X-Root: overlay\n",
      "local/app/_headers": "/*\n  X-App: overlay\n",
    },
    (dir) => {
      const h = siteHeaders(join(dir, "site"), join(dir, "local"));
      assert.deepEqual(h("/app/env.json"), { "X-App": "overlay" });
      assert.deepEqual(h("/"), { "X-Root": "overlay" });
      assert.deepEqual(h("/studio/"), { "X-Root": "overlay" });
      // a folder's own file in the site comes before the overlay's root
      assert.deepEqual(h("/docs/"), { "X-Docs": "site" });
      // no overlay: the site alone
      assert.deepEqual(siteHeaders(join(dir, "site"))("/app/"), { "X-App": "site" });
    },
  );
});

test("a site with no `_headers` gives `{}`", () => {
  withFolder({ "index.html": "", "app/index.html": "" }, (site) => {
    const h = siteHeaders(site);
    assert.deepEqual(h("/"), {});
    assert.deepEqual(h("/app/index.html"), {});
  });
});

test("a path's `..` never reaches a `_headers` outside the site", () => {
  withFolder({ _headers: "/*\n  X-Outside: yes\n", "site/_headers": ROOT, "site/index.html": "" }, (dir) => {
    const h = siteHeaders(join(dir, "site"));
    assert.deepEqual(h("/../x"), { "X-Root": "site" });
    // Windows' separator inside a segment: the site's parent there
    assert.deepEqual(h("/a\\..\\.."), { "X-Root": "site" });
  });
});
