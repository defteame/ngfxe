// SPDX-License-Identifier: MPL-2.0
// A registry's index in the browser: the twin of ngfxe-registry (src/emulator/libs/host/ngfxe-registry): the envelope
// every kind of download shares, read with every rule (read.rs), an entry that breaks one skipped with its reason, a
// part the index names checked by its size and SHA-256, and the field rules (lib.rs). The Rust is the one definition:
// `cargo xtask gen ts` writes what ngfxe-images makes of synthetic indexes (`listings` in
// ../generated/images-cases.json), and test/images-rules.test.ts holds ./rules.ts's `readListing`, which reads through
// this file, to every answer, messages included. Pure: the caller fetches, and hashes a part before handing it in. The
// web app checks no signature (the desktop and the command line do): `signing` is read and kept, nothing more.

import {
  allGraphic,
  asciiLower,
  codePoints,
  errorText,
  isControl,
  isObject,
  type Obj,
  parseU32,
  trim,
  utf8,
} from "./rust-str.ts";

/** The index's schema id this version reads. */
export const SCHEMA = "ngfxe.registry/1";
/** The index's schema family. */
export const FAMILY = "ngfxe.registry/";
/** A part's schema id. */
export const PART_SCHEMA = "ngfxe.registry.part/1";
/** A part's schema family. */
export const PART_FAMILY = "ngfxe.registry.part/";
/** The major version read. */
export const MAJOR = 1;
/** The index's file name in a published folder. */
export const INDEX_NAME = "registry.json";
/** The largest index or part read. */
export const DOC_MAX = 16 * 1024 * 1024;
const PARTS_MAX = 256;
const ENTRIES_MAX = 100_000;
const FILES_MAX = 64;
const FILE_MAX = 1024 * 1024 * 1024;
const PREVIEWS_MAX = 8;
const PREVIEW_MAX = 2 * 1024 * 1024;
/** The longest name, title or short text. */
export const SHORT_MAX = 80;
const DESCRIPTION_MAX = 4000;
const INDEX_DESCRIPTION_MAX = 1000;
const NOTICE_MAX = 500;
const REF_MAX = 2048;
const SEQUENCE_MAX = 2 ** 53 - 1;

/** A size and a SHA-256. */
export interface Blob {
  size: number;
  sha256: string;
}

/** One file of an entry (`File`). */
export interface File {
  role: string;
  name: string;
  path: string;
  urls: string[];
  size: number;
  sha256: string;
  type: string;
  encoding: string;
  unpacked: Blob | null;
  /** A reader that does not know its role may leave it out; false: the entry needs it. */
  optional: boolean;
}

/** What an entry needs. */
export interface Requires {
  ngfxe: string;
  products: string[];
}

/** A link to another entry. */
export interface Link {
  rel: string;
  id: string;
  registry: string;
}

/** One entry: the envelope's core and its kind's `data`. */
export interface Entry {
  id: string;
  kind: string;
  title: string;
  version: string;
  description: string;
  files: File[];
  previews: File[];
  licence: string;
  notice: string;
  added: string;
  updated: string;
  tags: string[];
  categories: string[];
  requires: Requires;
  links: Link[];
  data: Record<string, unknown>;
}

/** A part the index names. */
export interface PartRef {
  url: string;
  size: number;
  sha256: string;
  title: string;
  kinds: string[];
  products: string[];
  count: number | null;
}

/** A registry's index. */
export interface Index {
  schema: string;
  name: string;
  description: string;
  publisher: { name: string; url: string } | null;
  homepage: string;
  terms: string;
  takedown: string;
  updated: string;
  sequence: number;
  producer: { name: string; version: string } | null;
  signing: { scheme: string; key: string } | null;
  parts: PartRef[];
  entries: Entry[];
}

/** An index read: its entries that hold, and what was skipped (`at: why`). */
export interface Read {
  index: Index;
  skipped: string[];
}

/** Why a field, a file or an entry is not read, in the Rust's words (thrown inside the reader, caught where it says
 *  them). */
export class Why extends Error {
  override name = "Why";
}

/** Why an index or a part was refused whole, in `RegistryError`'s words. */
export class RegistryError extends Error {
  override name = "RegistryError";
}

// ---- the field rules (lib.rs), which ./rules.ts takes from here as ngfxe-images takes them from ngfxe-registry

export const isSafeName = (s: string): boolean =>
  s.length > 0 && s.length <= SHORT_MAX && /^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(s);
export const isSha256 = (s: string): boolean => /^[0-9a-f]{64}$/.test(s);
export function isShort(s: string, max: number): boolean {
  const cps = codePoints(s);
  return trim(s) !== "" && cps.length <= max && !cps.some(isControl);
}
export function isLine(s: string, max: number): boolean {
  const cps = codePoints(s);
  return cps.length <= max && !cps.some(isControl);
}
export function isPlain(s: string, max: number): boolean {
  const cps = codePoints(s);
  return cps.length <= max && !cps.some((c) => isControl(c) && c !== 0x0a);
}
export function isTime(s: string): boolean {
  const m = /^([0-9]{4})-([0-9]{2})-([0-9]{2})T([0-9]{2}):([0-9]{2}):([0-9]{2})Z$/.exec(s);
  if (!m) {
    return false;
  }
  const [mo, d, h, mi, se] = [m[2], m[3], m[4], m[5], m[6]].map(Number) as [number, number, number, number, number];
  return mo >= 1 && mo <= 12 && d >= 1 && d <= 31 && h <= 23 && mi <= 59 && se <= 59;
}
/** `is_http`: the first eight bytes, any case. */
export function isHttp(r: string): boolean {
  const b = utf8(r);
  if (b.length < 8 || (b.length > 8 && ((b[8] ?? 0) & 0xc0) === 0x80)) {
    return false; // shorter than eight bytes, or the eighth ends inside a character: `get(..8)` is none
  }
  const head = asciiLower(new TextDecoder().decode(b.subarray(0, 8)));
  return head.startsWith("http://") || head.startsWith("https://");
}
export function isRelative(r: string): boolean {
  return (
    r.length > 0 &&
    utf8(r).length <= REF_MAX &&
    !isHttp(r) &&
    r.split("/").every((seg) => seg !== "" && seg !== "." && seg !== ".." && /^[A-Za-z0-9._~+-]+$/.test(seg))
  );
}
export function isAbsolute(r: string): boolean {
  const at = r.indexOf("://");
  const rest = at < 0 ? "" : r.slice(at + 3);
  return utf8(r).length <= REF_MAX && isHttp(r) && rest !== "" && !rest.startsWith("/") && allGraphic(r);
}
export const isUrl = (r: string): boolean => isRelative(r) || isAbsolute(r);
export function isHttps(r: string): boolean {
  return isAbsolute(r) && r.slice(0, 8).toLowerCase() === "https://";
}
export function isDesignator(s: string): boolean {
  const at = s.indexOf("-");
  if (at < 0) {
    return false;
  }
  return /^[A-Z]{2,4}$/.test(s.slice(0, at)) && /^[A-Z0-9]{1,5}$/.test(s.slice(at + 1));
}
export const isLicence = (s: string): boolean => trim(s) !== "" && s.length <= 200 && /^[A-Za-z0-9.+:() -]+$/.test(s);
export function isMediaType(s: string): boolean {
  const at = s.indexOf("/");
  if (at < 0) {
    return false;
  }
  const [t, sub] = [s.slice(0, at), s.slice(at + 1)];
  return /^[a-z]+$/.test(t) && sub.length > 0 && sub.length <= 127 && /^[a-z0-9][a-z0-9.+-]*$/.test(sub);
}
/** `version_of`: `X.Y.Z`, whole numbers, no leading zero. */
export function versionOf(s: string): [number, number, number] | null {
  const parts = s.split(".");
  if (parts.length !== 3) {
    return null;
  }
  const n = parts.map((p) =>
    p.length > 0 && p.length <= 5 && (p === "0" || !p.startsWith("0")) && /^[0-9]+$/.test(p) ? Number(p) : null,
  );
  return n.every((x) => x !== null && x <= 0xffff_ffff) ? (n as [number, number, number]) : null;
}
export const isVersion = (s: string): boolean => versionOf(s) !== null;
export const isWord = (s: string): boolean => s.length > 0 && s.length <= 32 && /^[a-z0-9][a-z0-9-]*$/.test(s);
export const isRole = (s: string): boolean => /^[a-z]/.test(s) && isWord(s);
/** `Kind::parse`: `name/N`. */
export function kindOf(id: string): { name: string; major: number } | null {
  const at = id.indexOf("/");
  if (at < 0) {
    return null;
  }
  const [name, major] = [id.slice(0, at), id.slice(at + 1)];
  const ok = name.length > 0 && name.length <= 40 && /^[a-z][a-z0-9-]*$/.test(name) && /^[1-9][0-9]{0,2}$/.test(major);
  return ok ? { name, major: Number(major) } : null;
}
const isCategory = (s: string): boolean => {
  const segs = s.split("/");
  return segs.length >= 1 && segs.length <= 3 && segs.every(isWord);
};
const isTakedown = (s: string): boolean =>
  isHttps(s) ||
  (utf8(s).length <= 320 && s.startsWith("mailto:") && s.slice(7).includes("@") && !s.slice(7).includes(" "));
/** `PublicKey::parse`'s test: 64 lower-case hexadecimal digits once trimmed. */
const isKey = (s: string): boolean => {
  const t = trim(s);
  return t.length === 64 && /^[0-9a-f]{64}$/.test(t);
};

// ---- the reader (read.rs)

/** A field's value, `null` read as absent. */
const get = (o: Obj, name: string): unknown =>
  Object.prototype.hasOwnProperty.call(o, name) && o[name] !== null ? o[name] : undefined;
const missing = (name: string): string => `missing field \`${name}\``;

/** A whole number in `lo..=hi` (`as_u64`). */
function whole(v: unknown, lo: number, hi: number): number | null {
  return typeof v === "number" && Number.isInteger(v) && v >= 0 && v >= lo && v <= hi ? v : null;
}

/** A required string that passes `ok`, else the words (thrown as a plain string). */
function reqStr(o: Obj, name: string, ok: (s: string) => boolean, what: string): string {
  const v = get(o, name);
  if (v === undefined) {
    throw new Why(missing(name));
  }
  if (typeof v === "string" && ok(v)) {
    return v;
  }
  throw new Why(`the field \`${name}\` is not ${what}`);
}

const optStr = (o: Obj, name: string, ok: (s: string) => boolean): string => {
  const v = get(o, name);
  return typeof v === "string" && ok(v) ? v : "";
};

function optWords(o: Obj, name: string, ok: (s: string) => boolean, max: number): string[] {
  const v = get(o, name);
  if (!Array.isArray(v)) {
    return [];
  }
  return v.filter((x): x is string => typeof x === "string" && ok(x)).slice(0, max);
}

/** `major_of`: the major version of a schema id of `family`, `undefined` when not of it, or the words. */
function majorOf(schema: string, family: string): number | undefined {
  if (!schema.startsWith(family)) {
    return undefined;
  }
  const n = parseU32(schema.slice(family.length));
  if (n === null) {
    throw new Why(`its schema \`${schema}\` has no major version`);
  }
  return n;
}

function fileOf(v: unknown): File {
  if (!isObject(v)) {
    throw new Why("not an object");
  }
  const role = reqStr(v, "role", isRole, "a role");
  let name = "";
  const n = get(v, "name");
  if (n !== undefined) {
    if (typeof n !== "string" || !isSafeName(n)) {
      throw new Why("the field `name` is not a safe name");
    }
    name = n;
  }
  let path = "";
  const p = get(v, "path");
  if (p !== undefined) {
    if (typeof p !== "string" || !isRelative(p)) {
      throw new Why("the field `path` is not a relative path");
    }
    path = p;
  }
  let urls: string[] = [];
  const u = get(v, "urls");
  if (u !== undefined) {
    if (!Array.isArray(u) || u.length < 1 || u.length > 8 || !u.every((x) => typeof x === "string" && isUrl(x))) {
      throw new Why("the field `urls` is not a list of 1 to 8 URLs");
    }
    urls = u as string[];
  }
  if (path === "" && urls.length === 0) {
    throw new Why("neither `path` nor `urls`");
  }
  const sv = get(v, "size");
  if (sv === undefined) {
    throw new Why(missing("size"));
  }
  const size = whole(sv, 0, FILE_MAX);
  if (size === null) {
    throw new Why("the field `size` is not a whole number of bytes up to 1 GiB");
  }
  const sha256 = reqStr(v, "sha256", isSha256, "64 lower-case hexadecimal digits");
  const type = reqStr(v, "type", isMediaType, "a media type");
  let encoding = "";
  const e = get(v, "encoding");
  if (e !== undefined) {
    if (e !== "gzip") {
      throw new Why("the field `encoding` is not `gzip`");
    }
    encoding = "gzip";
  }
  let unpacked: Blob | null = null;
  const up = get(v, "unpacked");
  if (up !== undefined) {
    const us = isObject(up) ? whole(get(up, "size"), 0, FILE_MAX) : null;
    const uh = isObject(up) ? get(up, "sha256") : undefined;
    if (us === null || typeof uh !== "string" || !isSha256(uh)) {
      throw new Why("the field `unpacked` is not a size and a SHA-256");
    }
    unpacked = { size: us, sha256: uh };
  }
  if (encoding !== "" && unpacked === null) {
    throw new Why("`encoding` without `unpacked`");
  }
  if (encoding === "" && unpacked !== null) {
    throw new Why("`unpacked` without `encoding`");
  }
  const optional = get(v, "optional") ?? false;
  if (typeof optional !== "boolean") {
    throw new Why("the field `optional` is not true or false");
  }
  return { role, name, path, urls, size, sha256, type, encoding, unpacked, optional };
}

function previewOf(v: unknown): File | null {
  try {
    const f = fileOf(v);
    return ["image/png", "image/webp", "image/jpeg"].includes(f.type) && f.size <= PREVIEW_MAX && f.encoding === ""
      ? f
      : null;
  } catch {
    return null;
  }
}

function entryOf(v: unknown): Entry {
  if (!isObject(v)) {
    throw new Why("not an object");
  }
  const id = reqStr(v, "id", isSafeName, "a safe name");
  const kind = reqStr(v, "kind", (s) => kindOf(s) !== null, "a kind (`name/1`)");
  const title = reqStr(v, "title", (s) => isShort(s, SHORT_MAX), "short text");
  const fv = get(v, "files");
  if (fv === undefined) {
    throw new Why(missing("files"));
  }
  if (!Array.isArray(fv) || fv.length < 1 || fv.length > FILES_MAX) {
    throw new Why("the field `files` is not a list of 1 to 64 files");
  }
  const files = fv.map((f, i) => {
    try {
      return fileOf(f);
    } catch (why) {
      throw new Why(`files[${i}]: ${errorText(why)}`);
    }
  });
  const licence = reqStr(v, "licence", isLicence, "an SPDX expression or NOASSERTION");
  const added = reqStr(v, "added", isTime, "a time (YYYY-MM-DDTHH:MM:SSZ)");
  const data = get(v, "data");
  if (data === undefined) {
    throw new Why(missing("data"));
  }
  if (!isObject(data)) {
    throw new Why("the field `data` is not an object");
  }
  const pv = get(v, "previews");
  const previews = Array.isArray(pv)
    ? pv
        .map(previewOf)
        .filter((f): f is File => f !== null)
        .slice(0, PREVIEWS_MAX)
    : [];
  const rv = get(v, "requires");
  const requires: Requires = isObject(rv)
    ? { ngfxe: optStr(rv, "ngfxe", isVersion), products: optWords(rv, "products", isDesignator, 64) }
    : { ngfxe: "", products: [] };
  const lv = get(v, "links");
  const links: Link[] = Array.isArray(lv)
    ? lv
        .map((l): Link | null => {
          if (!isObject(l)) {
            return null;
          }
          const rel = get(l, "rel");
          const lid = get(l, "id");
          if (typeof rel !== "string" || !isRole(rel) || typeof lid !== "string" || !isSafeName(lid)) {
            return null;
          }
          return { rel, id: lid, registry: optStr(l, "registry", isHttps) };
        })
        .filter((l): l is Link => l !== null)
        .slice(0, 32)
    : [];
  return {
    id,
    kind,
    title,
    version: optStr(v, "version", (s) => isShort(s, SHORT_MAX)),
    description: optStr(v, "description", (s) => isPlain(s, DESCRIPTION_MAX)),
    files,
    previews,
    licence,
    notice: optStr(v, "notice", (s) => isLine(s, NOTICE_MAX)),
    added,
    updated: optStr(v, "updated", isTime),
    tags: optWords(v, "tags", isWord, 16),
    categories: optWords(v, "categories", isCategory, 8),
    requires,
    links,
    data,
  };
}

function partRefOf(v: unknown): PartRef {
  if (!isObject(v)) {
    throw new Why("not an object");
  }
  const url = reqStr(v, "url", isUrl, "a URL");
  const sv = get(v, "size");
  if (sv === undefined) {
    throw new Why(missing("size"));
  }
  const size = whole(sv, 1, DOC_MAX);
  if (size === null) {
    throw new Why("the field `size` is not a whole number of bytes up to 16 MiB");
  }
  const sha256 = reqStr(v, "sha256", isSha256, "64 lower-case hexadecimal digits");
  const count = get(v, "count");
  return {
    url,
    size,
    sha256,
    title: optStr(v, "title", (s) => isShort(s, SHORT_MAX)),
    kinds: optWords(v, "kinds", (s) => kindOf(s) !== null, 64),
    products: optWords(v, "products", isDesignator, 64),
    count: whole(count, 0, Number.MAX_SAFE_INTEGER),
  };
}

/** The entries of a document's list into `read`: each read, an id seen before skipped. */
function entries(list: unknown[], place: string, read: Read, seen: Set<string>): void {
  list.forEach((v, i) => {
    const vid = isObject(v) ? v.id : undefined;
    const at = typeof vid === "string" && isSafeName(vid) ? vid : `${place}entries[${i}]`;
    let e: Entry;
    try {
      e = entryOf(v);
    } catch (why) {
      read.skipped.push(`${at}: ${errorText(why)}`);
      return;
    }
    if (seen.has(e.id)) {
      read.skipped.push(`${e.id}: its id is listed twice`);
      return;
    }
    seen.add(e.id);
    read.index.entries.push(e);
  });
}

/** `Index::read` (`index`): an index, or a `RegistryError` in the Rust's words. `parsed`: the document already parsed. */
export function readIndex(bytes: Uint8Array, parsed: unknown): Read {
  if (bytes.length > DOC_MAX) {
    throw new RegistryError(`the registry's index is ${bytes.length} bytes: more than an index can be`);
  }
  const not = (why: string) => new RegistryError(`not a registry's index (${SCHEMA}): ${why}`);
  if (!isObject(parsed)) {
    throw not("it is not an object");
  }
  const schema = get(parsed, "schema");
  if (typeof schema !== "string") {
    throw not("it has no `schema`");
  }
  let major: number | undefined;
  try {
    major = majorOf(schema, FAMILY);
  } catch (why) {
    throw not(errorText(why));
  }
  if (major === undefined) {
    throw not(`its schema is \`${schema}\``);
  }
  if (major !== MAJOR) {
    throw new RegistryError(
      `the registry's index is \`${schema}\`; this ngfxe reads \`${SCHEMA}\` (a newer ngfxe reads it)`,
    );
  }
  const invalid = (why: unknown) => new RegistryError(`the registry's index: ${errorText(why)}`);
  let name: string;
  let updated: string;
  try {
    name = reqStr(parsed, "name", (s) => isShort(s, SHORT_MAX), "short text");
    updated = reqStr(parsed, "updated", isTime, "a time (YYYY-MM-DDTHH:MM:SSZ)");
  } catch (why) {
    throw invalid(why);
  }
  const sv = get(parsed, "sequence");
  if (sv === undefined) {
    throw invalid(missing("sequence"));
  }
  const sequence = whole(sv, 1, SEQUENCE_MAX);
  if (sequence === null) {
    throw invalid(`the field \`sequence\` is not a whole number from 1 to ${SEQUENCE_MAX}`);
  }
  const list = get(parsed, "entries");
  if (list === undefined) {
    throw invalid(missing("entries"));
  }
  if (!Array.isArray(list)) {
    throw invalid("the field `entries` is not a list");
  }
  const pv = get(parsed, "parts");
  const partsV = Array.isArray(pv) ? pv : [];
  if (partsV.length > PARTS_MAX) {
    throw invalid(`more than ${PARTS_MAX} parts`);
  }
  if (list.length > ENTRIES_MAX) {
    throw invalid(`more than ${ENTRIES_MAX} entries`);
  }
  const pub = get(parsed, "publisher");
  const pubName = isObject(pub) ? optStr(pub, "name", (s) => isShort(s, SHORT_MAX)) : "";
  const prod = get(parsed, "producer");
  const prodName = isObject(prod) ? optStr(prod, "name", (s) => isShort(s, SHORT_MAX)) : "";
  const prodVersion = isObject(prod) ? optStr(prod, "version", (s) => isShort(s, SHORT_MAX)) : "";
  const sig = get(parsed, "signing");
  const scheme = isObject(sig) ? optStr(sig, "scheme", (x) => x === "ed25519") : "";
  const key = isObject(sig) ? optStr(sig, "key", isKey) : "";
  const read: Read = {
    index: {
      schema,
      name,
      description: optStr(parsed, "description", (s) => isPlain(s, INDEX_DESCRIPTION_MAX)),
      publisher: isObject(pub) && pubName !== "" ? { name: pubName, url: optStr(pub, "url", isHttps) } : null,
      homepage: optStr(parsed, "homepage", isHttps),
      terms: optStr(parsed, "terms", isHttps),
      takedown: optStr(parsed, "takedown", isTakedown),
      updated,
      sequence,
      producer: prodName !== "" && prodVersion !== "" ? { name: prodName, version: prodVersion } : null,
      signing: scheme !== "" && key !== "" ? { scheme, key } : null,
      parts: [],
      entries: [],
    },
    skipped: [],
  };
  partsV.forEach((p, i) => {
    try {
      read.index.parts.push(partRefOf(p));
    } catch (why) {
      read.skipped.push(`parts[${i}]: ${errorText(why)}`);
    }
  });
  entries(list, "", read, new Set());
  return read;
}

/** `read_part`: a part's entries into `read` (`sha256`: the part's bytes', the caller's to compute), or the
 *  `RegistryError` (the read as it was). */
export function readPart(bytes: Uint8Array, sha256: string, part: PartRef, read: Read): void {
  const bad = (why: string) => new RegistryError(`the registry's part \`${part.url}\`: ${why}`);
  if (bytes.length !== part.size) {
    throw bad(`it is ${bytes.length} bytes; the index says ${part.size}`);
  }
  if (sha256 !== part.sha256) {
    throw bad("its SHA-256 is not the index's");
  }
  let v: unknown;
  try {
    v = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes));
  } catch (e) {
    throw bad(`not JSON: ${errorText(e)}`);
  }
  if (!isObject(v)) {
    throw bad("it is not an object");
  }
  const schema = get(v, "schema");
  if (typeof schema !== "string") {
    throw bad("it has no `schema`");
  }
  let major: number | undefined;
  try {
    major = majorOf(schema, PART_FAMILY);
  } catch (why) {
    throw bad(errorText(why));
  }
  if (major === undefined) {
    throw bad(`its schema is \`${schema}\``);
  }
  if (major !== MAJOR) {
    throw bad(`it is \`${schema}\`; this ngfxe reads \`${PART_SCHEMA}\``);
  }
  const list = get(v, "entries");
  if (list === undefined) {
    throw bad(missing("entries"));
  }
  if (!Array.isArray(list)) {
    throw bad("the field `entries` is not a list");
  }
  if (read.index.entries.length + list.length > ENTRIES_MAX) {
    throw bad(`more than ${ENTRIES_MAX} entries with the index's`);
  }
  entries(list, `${part.url} `, read, new Set(read.index.entries.map((e) => e.id)));
}

/** `PartRef::may_hold`. */
export const mayHold = (p: PartRef, kinds: string[]): boolean =>
  p.kinds.length === 0 || p.kinds.some((k) => kinds.includes(k));

/** `File::places`: `path`, then `urls`. */
export const places = (f: File): string[] => [...(f.path === "" ? [] : [f.path]), ...f.urls];
