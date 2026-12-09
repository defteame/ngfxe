// SPDX-License-Identifier: MPL-2.0
//
// The app's Worker (ngfxe.com's app. and app-dev.): its static files as they are, and the registry's flash images at
// the app's own `/images/`, read from the files' bucket (`ngfxe-files`, bound as FILES). Both environments' `env.json`
// now name the files' host instead (`registry`: files.ngfxe.com, the same bucket through the edge's cache, no Worker),
// so only a page loaded before that asks this path. On the app's host the images are reached as the page is: behind
// its access code where the environment is gated (dev: the visitor's code cookie travels with a same-origin fetch),
// open where it is public (prod). Nothing crosses origins, so no CORS rule is needed. Only `/images/*` runs this script
// (`run_worker_first`); every other path is served from the static files.
//
// - `/images/manifest.json` is the environment's offer pointer: MANIFEST names it in the bucket (`manifest.json`
//   prod's, `manifest-dev.json` dev's); `/images/registry.json` is the environment's registry's index, named as the
//   pointer is with `registry` for `manifest` (`registry.json`, `registry-dev.json`), and `/images/registry.json.sig`
//   its signature.
// - `/images/files/<sha256>.nor.gz`, `/images/files/<sha256>.stamp.json`, `/images/offer-<sha256>.json` (an offer's
//   copy; `/images/catalogue-<sha256>.json`, an older name, is answered alike): the store's immutable files, by their
//   keys in the bucket.
// - Anything else under `/images/` is not found; only GET and HEAD are answered.
// - A single range comes back 206 with its Content-Range (a download resumes with `Range: bytes=N-`); a conditional
//   request 304 (If-None-Match, If-Modified-Since) or 412; each answer carries the object's own Content-Type and
//   Cache-Control (set by the publisher: a year, immutable, for the files; no-cache for the pointers), its ETag,
//   nosniff, and Cross-Origin-Resource-Policy: same-origin, as the app's page needs under its isolation.
//
// It also answers `/clear-data` (`run_worker_first` too): the app's *Clear all data* asks there, last, for the browser
// to clear the site's storage outright (`Clear-Site-Data: "storage"`), which also resets the browser's count of it. A
// `POST` with the app's own header (`x-ngfxe-clear: storage`) and, where the browser says, from the site's own page
// (`Sec-Fetch-Site: same-origin`) gets it; anything else is refused, so a link or a form on another site can never
// clear a visitor's phones (a header of its own makes another site's request ask first, which is never allowed).

const MEMBER = /^files\/[0-9a-f]{64}\.(?:nor\.gz|stamp\.json)$/;
const OFFER = /^(?:offer|catalogue)-[0-9a-f]{64}\.json$/;

/**
 * The bucket's key for a request's path: `null` when the path is not under `/images/` (the static files answer), `""`
 * when it is but names nothing of the store.
 */
export function keyOf(path, manifest) {
  if (!path.startsWith("/images/")) return null;
  const rest = path.slice("/images/".length);
  if (rest === "manifest.json") return manifest;
  const index = manifest.replace(/^manifest/, "registry");
  if (rest === "registry.json") return index;
  if (rest === "registry.json.sig") return `${index}.sig`;
  if (MEMBER.test(rest) || OFFER.test(rest)) return rest;
  return "";
}

/** A range R2 answered with, as the bytes it covers of an object of `size` bytes. */
export function covered(range, size) {
  if (!range) return null;
  if ("suffix" in range) {
    const length = Math.min(range.suffix, size);
    return { offset: size - length, length };
  }
  const offset = range.offset ?? 0;
  const length = range.length ?? size - offset;
  return { offset, length: Math.max(0, Math.min(length, size - offset)) };
}

/** An object's headers. */
function headersOf(object) {
  const h = new Headers();
  object.writeHttpMetadata(h);
  h.set("etag", object.httpEtag);
  h.set("accept-ranges", "bytes");
  h.set("x-content-type-options", "nosniff");
  h.set("cross-origin-resource-policy", "same-origin");
  return h;
}

/** A short plain answer. */
function plain(status, text, extra = {}) {
  return new Response(`${text}\n`, {
    status,
    headers: { "content-type": "text/plain; charset=utf-8", "x-content-type-options": "nosniff", ...extra },
  });
}

/** The path that clears the site's storage, and the header its request must carry (the app's
 *  `core/browserStorage.ts`). */
export const CLEAR_PATH = "/clear-data";
export const CLEAR_HEADER = "x-ngfxe-clear";

/** `/clear-data`'s answer (module head). */
export function clearData(request) {
  const own = request.headers.get(CLEAR_HEADER) === "storage";
  const site = request.headers.get("sec-fetch-site");
  if (request.method !== "POST") return plain(405, "method not allowed", { allow: "POST" });
  if (!own || (site !== null && site !== "same-origin")) return plain(403, "refused");
  return new Response(null, {
    status: 204,
    headers: {
      "clear-site-data": '"storage"',
      "cache-control": "no-store",
      "x-content-type-options": "nosniff",
      "cross-origin-resource-policy": "same-origin",
    },
  });
}

/** A request's answer. */
export async function handle(request, env) {
  const url = new URL(request.url);
  if (url.pathname === CLEAR_PATH) return clearData(request);
  const key = keyOf(url.pathname, env.MANIFEST || "manifest.json");
  if (key === null) return env.ASSETS.fetch(request);
  if (request.method !== "GET" && request.method !== "HEAD") {
    return plain(405, "method not allowed", { allow: "GET, HEAD" });
  }
  if (key === "") return plain(404, "not found");
  if (request.method === "HEAD") {
    const object = await env.FILES.head(key);
    if (!object) return plain(404, "not found");
    const h = headersOf(object);
    h.set("content-length", String(object.size));
    return new Response(null, { status: 200, headers: h });
  }
  const object = await env.FILES.get(key, { range: request.headers, onlyIf: request.headers });
  if (!object) return plain(404, "not found");
  const h = headersOf(object);
  if (!("body" in object) || !object.body) {
    // a precondition not met: R2 gave the object's metadata alone
    const conditional = request.headers.has("if-none-match") || request.headers.has("if-modified-since");
    return new Response(null, { status: conditional ? 304 : 412, headers: h });
  }
  const part = request.headers.has("range") ? covered(object.range, object.size) : null;
  if (part) {
    h.set("content-range", `bytes ${part.offset}-${part.offset + part.length - 1}/${object.size}`);
    return new Response(object.body, { status: 206, headers: h });
  }
  return new Response(object.body, { status: 200, headers: h });
}

export default { fetch: handle };
