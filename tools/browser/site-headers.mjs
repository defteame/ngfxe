// SPDX-License-Identifier: MPL-2.0
// The build's own headers, as a static host applies them. `cargo xtask web` writes a `_headers` beside each page and at
// the build's root, rendered from the site's policy (`ngfxe_site_policy`: the CSP with the origins the page talks to,
// cross-origin isolation's three headers, `nosniff`, `no-referrer`, the paths with one header more). Every server on
// this machine that serves a build reads them here rather than restating the policy. The form is Cloudflare's and
// Netlify's: a path pattern, then its headers indented, `name: value`; a line starting with `#` is a comment.

import { existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

/** A `_headers` file's text read: `[pattern, [[name, value]…]]`, in the file's order. Blank and `#` lines are skipped,
 *  and so is a header line with no name or before any pattern. */
export function readHeaders(text) {
  const rules = [];
  for (const line of text.split("\n")) {
    const t = line.trim();
    if (t === "" || t.startsWith("#")) continue;
    if (!/^\s/.test(line)) rules.push([t, []]);
    else {
      const at = line.indexOf(":");
      const name = at < 0 ? "" : line.slice(0, at).trim();
      if (name !== "") rules.at(-1)?.[1].push([name, line.slice(at + 1).trim()]);
    }
  }
  return rules;
}

/** Whether a `_headers` pattern (`/*`, `/env.json`, `/pass/*`) matches a path relative to its file's folder. */
export function matches(pattern, rel) {
  return pattern.endsWith("*") ? rel.startsWith(pattern.slice(0, -1)) : rel === pattern;
}

/** The headers `rules` give a path relative to their file's folder: every matching pattern's, a later one's winning. */
export function headersOf(rules, rel) {
  const out = {};
  for (const [pattern, hs] of rules) if (matches(pattern, rel)) for (const [k, v] of hs) out[k] = v;
  return out;
}

/** Whether `name`, a path's first segment, names a folder of the site's own: never the site's parent (`..`), the site
 *  itself (`.`), or a segment holding a separator or a drive's colon. */
const ownFolder = (name) => name !== "" && name !== "." && name !== ".." && !/[\\/:]/.test(name);

/** The headers of a site's answers, by path. `site` is a build's folder; `overlay` a folder of files laid over it (the
 *  local environment's, a suite's), or null. A path's headers come from the `_headers` of its first folder in the site
 *  (`/app/…`: `app`), else of the site's root, the overlay's file before the site's in each, applied to the path
 *  relative to that file's folder; `{}` where neither folder holds one. Each folder's rules are read once. */
export function siteHeaders(site, overlay = null) {
  const cache = new Map();
  /** The `_headers` governing `folder` (`app`, `studio`, `` the root): the folder's own, else the root's, the
   *  overlay's before the site's in each, with the path prefix of the folder it is in; null where neither holds one. */
  const governing = (folder) => {
    if (!cache.has(folder)) {
      let found = null;
      for (const at of folder === "" ? [""] : [folder, ""]) {
        const f = [overlay, site].map((base) => base && join(base, at, "_headers")).find((g) => g && existsSync(g));
        if (f) {
          found = { prefix: at === "" ? "" : `/${at}`, rules: readHeaders(readFileSync(f, "utf8")) };
          break;
        }
      }
      cache.set(folder, found);
    }
    return cache.get(folder);
  };
  return (path) => {
    const first = path.split("/").filter(Boolean)[0] ?? "";
    const dir = join(site, first);
    const g = governing(ownFolder(first) && existsSync(dir) && statSync(dir).isDirectory() ? first : "");
    if (g === null) return {};
    // a path that does not start with its folder's prefix (`//app/…`) is matched whole
    const rel = path.startsWith(g.prefix) ? path.slice(g.prefix.length) : path;
    return headersOf(g.rules, rel || "/");
  };
}
