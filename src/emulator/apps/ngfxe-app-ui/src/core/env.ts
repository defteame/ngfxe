// SPDX-License-Identifier: MPL-2.0
// The app's environment file (`ngfxe_app_model::env`, `ngfxe.env/1`): `env.json` beside the page, served with it
// (`cargo xtask app render` writes each deployment's from `deploy/env/<name>.json`), read before the core starts, so
// one build is promoted unchanged and each environment says what differs: the relay the phone's internet goes to,
// whether the host links are on, and the access code's gate (the cookie the access link's page sets, which the app
// renews and offers to forget, `./gate.ts`). A page without one (a `404`: the dev server's), or with one this build
// does not read, starts with no internet through this computer (no relay) and the links to `ngfxe bridge` on this
// computer. The words are the core's (`ngfxe_app_model::internet`); this module only picks the way.
//
// The file last read is kept in the page's storage: a network that fails, or takes the request and does not answer it,
// starts the app with that copy instead of holding it. The copy opens nothing: what the file names is asked of its
// servers, which hold the access code to be right or not.

import {
  BRIDGE_LINKS,
  ENV_SCHEMA,
  host,
  inDesktop,
  nativeCore,
  NGFXE_REGISTRY,
  type EnvFile,
  type Host,
  type InternetWay,
  type Relay,
} from "@ngfxe/core";

/** Where the page runs, whether that is the desktop app's window, and whether its core is the host's own (`@ngfxe/core`'s:
 *  the host's answer, not a guess). */
export { host, inDesktop, nativeCore };
export type { Host };

/** The raw DPI of the monitor the desktop app's window is on (`@ngfxe/core/desktop`'s: null in a browser). */
export { monitorDpi } from "@ngfxe/core/desktop";

/** Where the desktop app keeps its data, and whether a portable copy's setting changed (`@ngfxe/core/desktop`'s: null
 *  in a browser). */
export { dataHome, keepData, type DataHome } from "@ngfxe/core/desktop";

import { getJson, pageStorage, setJson, type KeyStore } from "@ngfxe/ui-kit/storage";

import { cookieValue, isGateCookie } from "../pass/code";
import { flagText, resolveFlags, type Flags } from "./flags";

/** ngfxe's public registry: what a page reads where its environment names none (`ngfxe_app_model::env`'s). */
export { NGFXE_REGISTRY };

/** Where the environment file last read is kept (the page's storage). */
export const ENV_KEY = "ngfxe.env";

/** How long the file's answer is waited for, ms: where a copy of it is kept, as long as the service worker waits for the
 *  page's (`../sw/sw.ts`); where none is, longer, for the app would start without what the file names. */
export const ENV_WAIT_MS = { kept: 4000, first: 15000 };

/** The page's `env.json`: the file, or null when there is none or this build does not read it. Where the network does
 *  not give it, in time or at all, or its server fails (a `5xx`): the copy kept of the one last read, null without
 *  one. An answer that comes too late is kept for the next start. */
export async function loadEnv(
  fetcher: typeof fetch = globalThis.fetch.bind(globalThis),
  base: string = globalThis.location.href,
  store: KeyStore = pageStorage,
): Promise<EnvFile | null> {
  const kept = parseEnv(getJson(ENV_KEY, store));
  const asked = async (): Promise<EnvFile | null> => {
    try {
      const r = await fetcher(new URL("env.json", base), { cache: "no-cache", credentials: "same-origin" });
      if (r.status >= 500) return kept;
      // there is none (any more); another refusal, such as the gate's, says nothing of the file
      if (r.status === 404) store.remove(ENV_KEY);
      if (!r.ok) return null;
      const file: unknown = await r.json();
      const env = parseEnv(file);
      if (env !== null) setJson(ENV_KEY, file, store);
      return env;
    } catch {
      return kept;
    }
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<EnvFile | null>((ok) => {
    timer = setTimeout(
      () => {
        ok(kept);
      },
      kept === null ? ENV_WAIT_MS.first : ENV_WAIT_MS.kept,
    );
  });
  try {
    return await Promise.race([asked(), late]);
  } finally {
    clearTimeout(timer);
  }
}

function isRelay(v: unknown): v is Relay {
  if (typeof v !== "object" || v === null) return false;
  const r = v as Record<string, unknown>;
  return (
    typeof r.relay === "string" &&
    typeof r.wire === "number" &&
    (r.cookie === null || r.cookie === undefined || typeof r.cookie === "string")
  );
}

/** A value as an `env.json` of this build's schema, or null (unknown keys ignored, as by the Rust reader). */
export function parseEnv(v: unknown): EnvFile | null {
  if (typeof v !== "object" || v === null) return null;
  const o = v as Record<string, unknown>;
  if (o.schema !== ENV_SCHEMA || typeof o.env !== "string") return null;
  if (o.internet !== undefined && o.internet !== null && !isRelay(o.internet)) return null;
  if (o.links !== undefined && o.links !== null && typeof o.links !== "string") return null;
  if (o.gate !== undefined && o.gate !== null && !isGateCookie(o.gate)) return null;
  // the flags: what overrides the environment allows, the values it sets (each checked when resolved: `./flags.ts`)
  const overrides = o.overrides === "listed" ? "listed" : "any";
  const env: EnvFile = { schema: ENV_SCHEMA, env: o.env, public: o.public === true, overrides };
  if (typeof o.flags === "object" && o.flags !== null && !Array.isArray(o.flags)) {
    const flags: Record<string, boolean | string | number> = {};
    for (const [k, v] of Object.entries(o.flags as Record<string, unknown>)) {
      if (typeof v === "boolean" || typeof v === "string" || typeof v === "number") flags[k] = v;
    }
    env.flags = flags;
  }
  if (o.internet !== undefined) {
    env.internet = isRelay(o.internet) ? { ...o.internet, cookie: o.internet.cookie ?? null } : null;
  }
  if (o.links !== undefined) env.links = o.links;
  if (isGateCookie(o.gate)) env.gate = { cookie: o.gate.cookie, domain: o.gate.domain, days: o.gate.days };
  // the landing site beside the app: an origin, or nothing (any other form is no link)
  if (typeof o.site === "string" && isOrigin(o.site)) env.site = o.site;
  // the registry: an index's URL or its folder's, a path on the page's own site, or `null` for none; absent, ngfxe's
  // public registry (`imagesOf`)
  if (o.registry === null) env.registry = null;
  else if (typeof o.registry === "string" && (isImagesServer(o.registry) || isSitePath(o.registry))) {
    env.registry = o.registry;
  }
  // a development build's diagnostics (`ngfxe_app_model::env`'s `Diag`), never prod's: what the Privacy notice says
  if (o.env !== "prod" && typeof o.diag === "object" && o.diag !== null) {
    const note = (o.diag as Record<string, unknown>).note;
    if (typeof note === "string" && note.trim() !== "") env.diag = { note: note.slice(0, 400) };
  }
  return env;
}

/** What the Privacy notice adds about a development build's diagnostics, where the environment names them (null:
 *  none). */
export function diagNote(env: EnvFile | null): string | null {
  return env?.env !== "prod" && env?.diag ? env.diag.note : null;
}

/** Whether `v` is a registry on the page's own site (`ngfxe_app_model::env`'s rule): a path from its root, a folder
 *  (ending in `/`) or an index (`.json`), plain segments, no query. */
function isSitePath(v: string): boolean {
  const segs = v.slice(1).split("/");
  return (
    v.startsWith("/") &&
    !v.startsWith("//") &&
    segs.every((s) => s !== "." && s !== ".." && /^[A-Za-z0-9._~+-]*$/.test(s)) &&
    (v.endsWith("/") || (v.endsWith(".json") && !v.endsWith("/.json")))
  );
}

/** The hosts an `http://` origin may name (`ngfxe_host::url::is_loopback_host`). */
const LOOPBACK_HOSTS: readonly string[] = ["127.0.0.1", "localhost", "[::1]"];

const httpOnLoopback = (u: URL): boolean => u.protocol === "http:" && LOOPBACK_HOSTS.includes(u.hostname);

/** Whether `v` is a registry server as the environment's files write one (`ngfxe_app_model::env`'s rule): `https://`
 *  (or `http://` on loopback), a host, and its folder (ending in `/`) or its manifest (`.json`); no query. */
function isImagesServer(v: string): boolean {
  try {
    const u = new URL(v);
    const path = u.pathname;
    return (
      (u.protocol === "https:" || httpOnLoopback(u)) &&
      (path.endsWith("/") || (path.endsWith(".json") && !path.endsWith("/.json"))) &&
      // what the browser parsed is what the file wrote: no query, no credentials, no `..` or case folded away (an
      // origin alone gains its `/`)
      (u.href === v || u.href === `${v}/`) &&
      !/[?#]/.test(v) &&
      u.username === ""
    );
  } catch {
    return false;
  }
}

/** Where the core's flash images come from, and how they are asked:
 *  - the flag `debug.images` (`?images=`, where the environment allows overrides), asked like any server, without the
 *    site's cookies;
 *  - else the registry the environment names (`registry`; a path is on the page's own site), with the site's cookies
 *    (`credentials: "include"`: it may stand behind the access code, on another origin of the same site);
 *  - none where it says `"registry": null` (the core lists nothing);
 *  - else ngfxe's public registry, asked like any public site (no environment file, or one that names none). Where the
 *    core is the host's own (`native`: the desktop app's), none by default: the host keeps its registries itself and
 *    asks nothing until the person switches one on. */
export function imagesOf(
  env: EnvFile | null,
  flags: Flags,
  base: string = globalThis.location.href,
  native: boolean = nativeCore(),
): { images?: string; imagesCredentials?: RequestCredentials } {
  const given = flagText(flags, "debug.images");
  if (given !== "") return { images: new URL(given, base).href };
  if (typeof env?.registry === "string")
    return { images: new URL(env.registry, base).href, imagesCredentials: "include" };
  if (env?.registry === null) return { images: "" };
  return native ? {} : { images: NGFXE_REGISTRY };
}

/** Whether `v` is an origin as the environment's files write one (`ngfxe_app_model::env`'s rule): `https://` and a host
 *  with no path, or `http://` on loopback. */
function isOrigin(v: string): boolean {
  try {
    const u = new URL(v);
    return (u.protocol === "https:" || httpOnLoopback(u)) && u.origin === v;
  } catch {
    return false;
  }
}

/** The landing site's name as a link to it shows it: its host (`ngfxe.com`). */
export function siteName(site: string): string {
  return new URL(site).host;
}

/** The landing site the environment names (its origin), for the app's link back to it: none without an environment, in
 *  one that names none, or in the desktop app (its window is no site's). */
export function siteOf(env: EnvFile | null, desktop: boolean = inDesktop()): string | null {
  if (desktop) return null;
  return env?.site ?? null;
}

/** The internet's way the environment names (none without an environment, or in one that names no relay: off, in the
 *  core's words); the page holds the access code when `cookies` carries the relay's cookie. */
export function internetOf(env: EnvFile | null, cookies: string): InternetWay {
  const r = env?.internet;
  if (r === undefined || r === null) return { kind: "off", reason: "" };
  return {
    kind: "relay",
    relay: r.relay,
    cookie: r.cookie,
    code: r.cookie === null || cookieValue(cookies, r.cookie) !== null,
  };
}

/** Where the host links' WebSockets go: the flag `debug.links` (`?links=`, where the environment allows overrides;
 *  `flags` the page's, else resolved from `search`), else the environment's (`null`: off, an empty string), else `ngfxe
 *  bridge` on this computer (`BRIDGE_LINKS`). */
export function linksOf(search: string, env: EnvFile | null, flags: Flags = resolveFlags(search, env, null)): string {
  const given = flagText(flags, "debug.links");
  if (given !== "") return given;
  if (env?.links === null) return "";
  if (typeof env?.links === "string") return env.links;
  return BRIDGE_LINKS;
}
