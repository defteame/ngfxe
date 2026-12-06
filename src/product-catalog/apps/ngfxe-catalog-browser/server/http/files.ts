// SPDX-License-Identifier: MPL-2.0
// Files from disk: the pictures' display copies, the held originals, the catalog's text files and the built page.

import { createHash } from "node:crypto";
import { createReadStream, existsSync, readFileSync, statSync } from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import { extname, join, normalize, sep } from "node:path";

import { ORIGINAL_FORMATS, type OriginalFormat } from "../../src/model/generated/schema.ts";
import { PAGE_ROOTS } from "../../src/model/routes.ts";
import type { Catalog } from "../catalog/catalog.ts";
import { problem, send } from "./bodies.ts";

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
  ".map": "application/json",
};

/** Content types of the display copies, by extension. */
const PICTURE_TYPES: Record<string, string> = { ".webp": "image/webp", ".jpg": "image/jpeg" };

/** Content types of the held originals, by their format (`original_format`); a format the schema adds is a type
 *  error here until it has one. */
const ORIGINAL_MIME: Readonly<Record<OriginalFormat, string>> = {
  jpg: "image/jpeg",
  png: "image/png",
  tif: "image/tiff",
  eps: "application/postscript",
  gif: "image/gif",
  webp: "image/webp",
  bmp: "image/bmp",
};
/** The same, by extension. */
const ORIGINAL_TYPES = new Map(ORIGINAL_FORMATS.map((f) => [`.${f}`, ORIGINAL_MIME[f]]));

/** The catalog's root files the page may show as text. */
const ROOT_TEXT = new Set([
  "index.yaml",
  "hardware.yaml",
  "corrections.yaml",
  "sources.yaml",
  "SCHEMA.md",
  "README.md",
  "OVERVIEW.md",
]);
/** A product folder's files the page may show as text. */
const FOLDER_TEXT = new Set(["facts.yaml", "builds.yaml"]);
/** A family's page, beside its generation's folders (`dct4/family-tiku.md`). */
const FAMILY_PAGE = /^family-[a-z0-9][a-z0-9-]*\.md$/;

/** A file's SHA-256, read as a stream. */
function sha256Of(path: string): Promise<string> {
  return new Promise((done, fail) => {
    const hash = createHash("sha256");
    createReadStream(path)
      .on("error", fail)
      .on("data", (chunk) => hash.update(chunk))
      .on("end", () => done(hash.digest("hex")));
  });
}

/** Streams a file from disk; 304 when the browser's copy is current. */
export function file(req: IncomingMessage, res: ServerResponse, path: string, type: string, cache: string): void {
  let stat;
  try {
    stat = statSync(path);
  } catch {
    problem(res, 404, "not found");
    return;
  }
  if (!stat.isFile()) {
    problem(res, 404, "not found");
    return;
  }
  const etag = `"${stat.size}-${Math.round(stat.mtimeMs)}"`;
  res.setHeader("ETag", etag);
  if (req.headers["if-none-match"] === etag) {
    res.writeHead(304, { "Cache-Control": cache });
    res.end();
    return;
  }
  res.writeHead(200, { "Content-Type": type, "Content-Length": stat.size, "Cache-Control": cache });
  if (req.method === "HEAD") res.end();
  else
    createReadStream(path)
      .on("error", () => res.destroy())
      .pipe(res);
}

/** Serves a display copy, unchanged, only if its product type records it and the pictures' folder holds it. Asked by
 *  its current version (`?v=`), it may be kept for good. */
export function photo(
  req: IncomingMessage,
  res: ServerResponse,
  catalog: Catalog,
  [generation = "", folder = "", name = ""]: readonly string[],
  version: string | null,
): void {
  const type = PICTURE_TYPES[extname(name).toLowerCase()];
  const picture =
    type === undefined ? null : catalog.picture(`${generation}/${folder}`, `${generation}/${folder}/${name}`);
  if (type === undefined || picture === null) {
    problem(res, 404, "no such photo");
    return;
  }
  const path = join(catalog.picturesPath, generation, folder, name);
  file(req, res, path, type, version === picture.v ? "private, max-age=31536000, immutable" : "no-cache");
}

/** Serves a held original only when the originals folder is set and the file's size and SHA-256 match its record
 *  (409 otherwise). `verified` keeps, by path, the size and time at which a file's digest matched. */
export async function original(
  req: IncomingMessage,
  res: ServerResponse,
  catalog: Catalog,
  [generation = "", folder = "", name = ""]: readonly string[],
  verified: Map<string, string>,
): Promise<void> {
  if (catalog.originalsPath === null) {
    problem(
      res,
      404,
      "this server serves no original: the catalog's originals are held outside the repository; start the server with --originals <dir> (CATALOG_ORIGINALS_DIR) to serve them",
    );
    return;
  }
  const held = catalog.heldOriginal(`${generation}/${folder}`, name);
  if (held === null) {
    problem(res, 404, "no such original in the originals folder");
    return;
  }
  const stat = statSync(held.path);
  if (held.bytes !== null && stat.size !== held.bytes) {
    problem(res, 409, `the originals folder's ${name} is ${stat.size} bytes; its record says ${held.bytes}`);
    return;
  }
  const stamp = `${stat.size}-${Math.round(stat.mtimeMs)}`;
  if (held.sha256 !== null && verified.get(held.path) !== stamp) {
    const sha = await sha256Of(held.path);
    if (sha !== held.sha256) {
      problem(res, 409, `the originals folder's ${name} is not the recorded original: its SHA-256 is ${sha}`);
      return;
    }
    verified.set(held.path, stamp);
  }
  res.setHeader("Content-Disposition", `inline; filename="${name}"`);
  file(req, res, held.path, ORIGINAL_TYPES.get(extname(name)) ?? "application/octet-stream", "no-cache");
}

/** Serves a YAML or Markdown file of the catalog as plain text: a root file, a generation's README or family page, a
 *  product folder's two files. */
export function text(req: IncomingMessage, res: ServerResponse, catalog: Catalog, parts: readonly string[]): void {
  const name = parts.at(-1) ?? "";
  const ok =
    (parts.length === 1 && ROOT_TEXT.has(name)) ||
    (parts.length === 2 && (name === "README.md" || FAMILY_PAGE.test(name))) ||
    (parts.length === 3 && FOLDER_TEXT.has(name));
  if (!ok) {
    problem(res, 404, "not a file of the catalog the page shows");
    return;
  }
  file(req, res, join(catalog.rootPath, ...parts), "text/plain; charset=utf-8", "no-cache");
}

/** Serves the built page: a file of `dist/`, or index.html for a page's route (`PAGE_ROOTS`); for any other path the
 *  page too, with a 404, so it says no page is there. */
export function page(req: IncomingMessage, res: ServerResponse, dist: string, path: string): void {
  const index = join(dist, "index.html");
  if (!existsSync(index)) {
    send(
      res,
      503,
      "text/plain; charset=utf-8",
      "The catalog browser's page is not built: run `npm start` in src/product-catalog/apps/ngfxe-catalog-browser, or `npm run dev` for the development server.\nThe data is served: see /api/status.\n",
    );
    return;
  }
  const wanted = normalize(join(dist, ...path.split("/")));
  if (path !== "/" && wanted.startsWith(dist + sep) && existsSync(wanted) && statSync(wanted).isFile()) {
    const type = TYPES[extname(wanted)] ?? "application/octet-stream";
    // Vite names built assets by their content hash, so they can be cached for good
    file(req, res, wanted, type, path.startsWith("/assets/") ? "public, max-age=31536000, immutable" : "no-cache");
    return;
  }
  if (extname(path) !== "") {
    problem(res, 404, "not found");
    return;
  }
  const root = path.split("/")[1] ?? "";
  send(res, PAGE_ROOTS.includes(root) ? 200 : 404, "text/html; charset=utf-8", readFileSync(index), "no-cache");
}
