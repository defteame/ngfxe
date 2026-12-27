// SPDX-License-Identifier: MPL-2.0
// What the installable page's service worker (`src/sw/sw.ts`) does with each request of a page it controls: the rules
// alone, tested here; the worker holds the caches.
// - The page (a visit to its folder): network first, so an online visit gets the latest page with the site's headers
//   and the access gate's answers (`403`, `429`, a redirect to the front door) as given, never kept; offline or on a
//   `5xx`, the page kept at install.
// - The installed app's start on a gated site (`pass/?start`, the manifest's `start_url`): the access link's page,
//   always the site's; offline, the kept page.
// - The build's files (`./build.ts`'s lists), the skins' pictures (`skins/`), a development build's other themes
//   (`themes/`) and its diagnostics collector (`diag/`): the kept copy first; one not kept yet is fetched and kept if
//   it came whole (`200`, same origin, not redirected).
// - Everything else goes to the network untouched: `env.json`, the pre-built images (`images/`: the core keeps them in
//   the page's storage), the built-in sounds (`sounds/`, likewise), the access link's page, other origins (the
//   gateway's relay, a registry elsewhere), and requests that are not a GET, ask for a range or carry their own
//   `Authorization`.

import { PAGE, type Build } from "./build";

/** What the worker does with a request. */
export type Route = "page" | "start" | "file" | "network";

/** A request as the worker reads it: its path from the worker's folder (no query), query, whether it is a navigation,
 *  its method, whether it asks for a range, carries its own `Authorization`, and is of the worker's origin. */
export interface Asked {
  path: string;
  search: string;
  navigate: boolean;
  method: string;
  range: boolean;
  authorized: boolean;
  sameOrigin: boolean;
}

/** Kept on use: the built-in skins' files beside the page, asked with their package's sum (`../../core/skinFiles.ts`),
 *  and a development build's other themes and diagnostics collector, each named by its bytes' hash
 *  (`@ngfxe/ui-tokens/vite`, `../../../build/diag.ts`). */
export const KEPT_ON_USE = ["skins/", "themes/", "diag/"];

/** A request's route. */
export function routeOf(a: Asked, build: Build): Route {
  if (!a.sameOrigin || a.method !== "GET" || a.range || a.authorized) return "network";
  if (a.navigate) {
    if (a.path === "" || a.path === "index.html") return "page";
    if (a.path === "pass/" && new URLSearchParams(a.search).has("start")) return "start";
    return "network";
  }
  if (a.path === "" || a.path === PAGE) return "network";
  if (build.shell.includes(a.path) || build.later.includes(a.path)) return "file";
  if (KEPT_ON_USE.some((p) => a.path.startsWith(p))) return "file";
  return "network";
}

/** What a `file` is kept under: one of the build's by its path; one kept on use by its path and query, so a skin's
 *  picture that a later build's page asks with another sum is fetched, never answered with the copy kept here. */
export function keptAs(path: string, search: string, build: Build): string {
  return build.shell.includes(path) || build.later.includes(path) ? path : path + search;
}

export interface Answer {
  status: number;
  type: string;
  redirected: boolean;
}

/** Whether a response may be kept as a build file: whole, same origin, not redirected. */
export function keepable(r: Answer): boolean {
  return r.status === 200 && r.type === "basic" && !r.redirected;
}

/** Whether the network's answer to a page visit is what the browser gets (else the kept page stands in): the page
 *  itself, and the gate's refusals, rate limits and redirects (`opaqueredirect`), the site's word and never kept. A
 *  failing server gives way to the kept page. */
export function networkAnswers(r: Answer): boolean {
  if (r.type === "opaqueredirect") return true;
  return r.status < 500;
}

/** The worker's caches, by build version (another page of the origin may have its own). */
const CACHE_PREFIX = "ngfxe-app-";

export function cacheName(version: string): string {
  return `${CACHE_PREFIX}${version}`;
}

/** Whether `name` is this worker's cache of a build other than `version` (dropped when it takes over). */
export function staleCache(name: string, version: string): boolean {
  return name.startsWith(CACHE_PREFIX) && name !== cacheName(version);
}

/** The files a kept page names (`./assets/…`, `./pass/code-….js`): each must be a file of the same build, else the page
 *  and build came from two deploys and nothing is kept. */
export function namedFiles(html: string): string[] {
  const out = new Set<string>();
  for (const m of html.matchAll(/(?:src|href)="\.\/([^"#?]+)"/g)) if (m[1] !== undefined) out.add(m[1]);
  return [...out];
}

/** A file name carrying its bytes' hash: ten hex digits between its last two dots, the form `@ngfxe/ui-tokens`'s
 *  `vite.ts` gives theme files (`short()`: a SHA-256's first ten; `theme.4c4a92f610.css`) and `../../../build/diag.ts`
 *  the collector (`collector.b467cf0ca0.js`). */
const HASHED_NAME = /\.[0-9a-f]{10}\.[^./]+$/;

/** What a kept page names that its build does not hold (the install's check, `../../sw/sw.ts`): the page and the build
 *  came from two deploys, and nothing is kept. A kept-on-use file (KEPT_ON_USE) named by its hash (HASHED_NAME) is in
 *  no build list and never another build's, so it is allowed: a development build's other themes. A kept-on-use file
 *  named otherwise (a skin's picture) may not be named: another build's bytes could share its name. A release's page
 *  names none. */
export function foreignFiles(html: string, build: Build): string[] {
  const keptOnUse = (f: string) => KEPT_ON_USE.some((p) => f.startsWith(p)) && HASHED_NAME.test(f);
  return namedFiles(html).filter((f) => !build.shell.includes(f) && !keptOnUse(f));
}
