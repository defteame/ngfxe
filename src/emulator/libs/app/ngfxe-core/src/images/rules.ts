// SPDX-License-Identifier: MPL-2.0
// The pre-built images' rules in the browser: the twin of ngfxe-images (src/emulator/libs/host/ngfxe-images): the
// manifest read and checked (manifest.rs, manifest/read.rs), an image's fit and the offer (offer.rs), what came down
// checked (verify.rs: sizes and SHA-256s by crypto.subtle, the gzip member inflated by the browser's
// DecompressionStream, the factory stamp's facts), the die cache's layout (cache.rs), and where a manifest is and what
// its references name (source.rs). They run as TypeScript, not as the Rust in a wasm module, so the offer waits on no
// module's fetch and hashing and inflating members of up to 64 MiB stay the browser's own. The rules exist twice and
// the Rust is their one definition: `cargo xtask gen ts` writes what it makes of synthetic inputs to
// ../generated/images-cases.json, and test/images-rules.test.ts holds this file to every case, messages included. The
// field rules are ./registry.ts's (as ngfxe-images' are ngfxe-registry's), and ./rust-str.ts reads text as Rust's
// `str` does. Pure: no storage, no network (./layer.ts fetches and installs).
//
// Where JavaScript cannot see what Rust sees, the twin differs: a number written `3.0` is 3 here (JSON.parse keeps no
// difference; serde_json refuses it where a whole number is due), and a number past 2^53 is read as JavaScript reads
// it. ngfxe publishes neither.

import { sha256Of } from "../worker/layer.ts";
import * as registry from "./registry.ts";
import { allGraphic, asciiLower, cmpStr, debugStr, errorText, isObject, type Obj, parseU32, trim } from "./rust-str.ts";

/** The schema id this version reads (`manifest::SCHEMA`). */
export const SCHEMA = "ngfxe.images/1";
/** The schema family. */
export const FAMILY = "ngfxe.images/";
/** The major version read. */
export const MAJOR = 1;
/** The manifest's file name in a published folder. */
export const MANIFEST_NAME = "manifest.json";
/** An image's file's encoding. */
export const GZIP = "gzip";
/** The largest die. */
export const IMAGE_MAX = 64 * 1024 * 1024;
/** The largest image file: a die's gzip member, stored blocks at worst. */
export const FILE_MAX = IMAGE_MAX + IMAGE_MAX / 8192 + 4096;
/** The largest factory stamp. */
export const STAMP_MAX = 1024 * 1024;
/** The largest manifest read. */
export const MANIFEST_MAX = 16 * 1024 * 1024;
/** The factory stamp's schema id. */
export const STAMP_SCHEMA = "ngfxe.factory.stamp/1";
const TEXT_MAX = 200;
/** The longest notes on an entry, in characters (`manifest::NOTES_MAX`). */
export const NOTES_MAX = 500;

/** A file's size and SHA-256. */
export interface Sized {
  size: number;
  sha256: string;
}

/** A file the server holds. */
export interface Remote extends Sized {
  url: string;
  encoding: string | null;
  /** Further places with the same bytes, tried in order after `url` (a registry's mirrors; a manifest has none). */
  mirrors?: string[];
}

/** One of an image's other media (`Medium`): the file beside its die (`final.nand`), its bytes and where they come
 *  from. */
export interface Medium {
  name: string;
  image: Sized;
  file: Remote;
}

/** The translator's profile that may come with a die (`Profile`): it decides nothing but speed, so a page that cannot
 *  have it goes on without it. */
export interface Profile {
  image: Sized;
  file: Remote;
}

/** One pre-built image, as the manifest lists it, or a registry's index for one of a lay of its own. */
export interface Image {
  id: string;
  build: string;
  product: string;
  model: string;
  firmware: string;
  firmware_date: string;
  board: string;
  board_title: string;
  hwid: string | null;
  factory: number;
  machine_behaviour: number;
  made: string;
  image: Sized;
  file: Remote;
  stamp: Remote | null;
  /** The entry's notes (an addition to /1): empty when it has none, or when they are not one line of text. */
  notes: string;
  /** Its other media; empty for a die of one medium, every image of a manifest. */
  media: Medium[];
  /** The lay procedure that made the die where that procedure has a pair of its own (`Ours`' lays), every die of more
   *  than one medium among them; empty for one judged by the one pair. */
  procedure: string;
  /** The translator's profile made for it, when one is published; left out for none, and no part of what the die is. */
  profile?: Profile;
}

/** `Image::of_own_lay`: whether it was laid by a procedure with a pair of its own, a [[KIND_MEDIA]] entry, never in a
 *  manifest, kept in the factory's own folder. */
export const ofOwnLay = (img: { procedure?: string }): boolean => (img.procedure ?? "") !== "";

/** A manifest. */
export interface Manifest {
  schema: string;
  made: string;
  producer: { name: string; version: string };
  images: Image[];
}

/** What this ngfxe makes dies with. */
export interface This {
  factory: number;
  machine_behaviour: number;
}

/** A lay procedure with a pair of its own (`offer::Lay`). */
export interface Lay extends This {
  procedure: string;
}

/** What this ngfxe makes every die with (`offer::Ours`): one pair for the images of one medium, and one for each lay
 *  with its own. A page that offers no such lay's phones names none, and is offered none of their images. */
export interface Ours extends This {
  lays?: readonly Lay[];
}

/** What a reader takes of a registry (`listing::Reads`): its ngfxe version, and the lays whose dies it runs. */
export interface Reads {
  version: string;
  lays: readonly Lay[];
}

/** What the die cache holds of an image's build at its factory revision. */
export type Local = { kind: "absent" } | { kind: "here" } | { kind: "other"; sha256: string };

/** Whether an image fits this ngfxe. */
export type Fit =
  | { kind: "same" }
  | { kind: "other-factory"; theirs: number; ours: number }
  | { kind: "other-machine"; theirs: number; ours: number };

/** What a frontend offers for a row. */
export type Action = "download" | "replace" | "power-on";

/** One image as a frontend shows it (`offer::Row`). */
export interface Row {
  id: string;
  build: string;
  product: string;
  model: string;
  firmware: string;
  firmware_date: string;
  board: string;
  board_title: string;
  hwid: string | null;
  factory: number;
  machine_behaviour: number;
  made: string;
  size: number;
  download: number;
  local: Local;
  fit: Fit;
  /** The offer's notes on it (empty: none). */
  notes: string;
  /** How many other media its die has; left out for none. */
  media?: number;
  /** The lay procedure that made it, where that procedure has a pair of its own; left out for one judged by the one
   *  pair. */
  procedure?: string;
}

/** The rows of one model. */
export interface Group {
  model: string;
  product: string;
  rows: Row[];
}

// ---- names, hashes, references (manifest.rs; its field rules are ./registry.ts's)

/** An image's id: `<build>-r<factory>-m<machine behaviour>`. */

/** An image's file name in a published folder. */
export const fileName = (id: string): string => `${id}.nor.gz`;

/** The file name in a published folder of the medium `ext` (`nand`) of an image. */
export const mediumFileName = (id: string, ext: string): string => `${id}.${ext}.gz`;

/** `medium_ext`: the own name of a medium kept beside a die as `name` (`final.nand`: `nand`), null for a name that is
 *  not one beside the die. */
export function mediumExt(name: string): string | null {
  const ext = /^final\.([a-z0-9]{1,16})$/.exec(name)?.[1];
  return ext === undefined || ext === "nor" ? null : ext;
}

/** The largest translator profile that comes with a die, unpacked. */
export const PROFILE_MAX = 8 * 1024 * 1024;
/** The most other media of an image. */
export const MEDIA_MAX = 3;

function checkRemote(what: string, r: Remote, max: number): string | null {
  if (!registry.isUrl(r.url)) {
    return `${what}.url \`${r.url}\` is neither a plain relative path nor an http(s) URL`;
  }
  if (r.size === 0 || r.size > max) {
    return `${what}.size ${r.size} is not 1 to ${max} bytes`;
  }
  if (!registry.isSha256(r.sha256)) {
    return `${what}.sha256 is not 64 lower-case hex digits`;
  }
  return null;
}

/** A medium and its gzip member checked; `at` before their fields' names (empty for the die's own). */
function checkMember(at: string, image: Sized, file: Remote): string | null {
  if (image.size === 0 || image.size > IMAGE_MAX) {
    return `${at}image.size ${image.size} is not 1 to ${IMAGE_MAX} bytes`;
  }
  if (!registry.isSha256(image.sha256)) {
    return `${at}image.sha256 is not 64 lower-case hex digits`;
  }
  const bad = checkRemote(`${at}file`, file, FILE_MAX);
  if (bad !== null) {
    return bad;
  }
  if (file.encoding !== GZIP) {
    const enc = file.encoding === null ? "None" : `Some(${debugStr(file.encoding)})`;
    return `${at}file.encoding is ${enc}; ${SCHEMA} files are \`${GZIP}\``;
  }
  return null;
}

/** An image's other media and its lay checked: at most [[MEDIA_MAX]] media, each beside the die under a name of its
 *  own; a die with any, or with a lay of its own, has that lay and the stamp that names what it holds. */
function checkMedia(img: Image): string | null {
  if (img.media.length === 0 && !ofOwnLay(img)) {
    return null;
  }
  if (img.media.length > MEDIA_MAX) {
    return `it has ${img.media.length} other media: at most ${MEDIA_MAX}`;
  }
  for (const [i, m] of img.media.entries()) {
    if (mediumExt(m.name) === null) {
      return `medium \`${m.name}\` is not a name beside the die (\`final.nand\`)`;
    }
    if (img.media.slice(0, i).some((o) => o.name === m.name)) {
      return `medium \`${m.name}\` is listed twice`;
    }
    const bad = checkMember(`${m.name}.`, m.image, m.file);
    if (bad !== null) {
      return bad;
    }
  }
  if (!registry.isSafeName(img.procedure)) {
    return `procedure \`${img.procedure}\` is not a safe name`;
  }
  return img.stamp === null ? "it has no stamp: a die of a lay of its own has one" : null;
}

/** `Profile::check`: why a translator's profile is refused, or null. */
const checkProfile = (p: Profile): string | null =>
  p.image.size > PROFILE_MAX
    ? `profile.image.size ${p.image.size} is not 1 to ${PROFILE_MAX} bytes`
    : checkMember("profile.", p.image, p.file);

/** What an image's die is in all, every medium of it. */
export const imageSize = (img: Image): number => img.media.reduce((n, m) => n + m.image.size, img.image.size);

/** What comes down for it: its members. */
export const downloadSize = (img: Image): number => img.media.reduce((n, m) => n + m.file.size, img.file.size);

/** `Image::check`: why an entry is refused, or null. */
export function checkImage(img: Image): string | null {
  if (!registry.isSafeName(img.id)) {
    return `id \`${img.id}\` is not a safe name (letters, digits, \`.\`, \`_\`, \`-\`)`;
  }
  if (!registry.isSafeName(img.build)) {
    return `build \`${img.build}\` is not a safe name`;
  }
  for (const [what, v] of [
    ["product", img.product],
    ["model", img.model],
    ["firmware", img.firmware],
    ["board", img.board],
  ] as const) {
    if (!registry.isShort(v, registry.SHORT_MAX)) {
      return `${what} \`${v}\` is empty or not one line of text`;
    }
  }
  for (const [what, v] of [
    ["firmware_date", img.firmware_date],
    ["board_title", img.board_title],
    ["made", img.made],
  ] as const) {
    if (v !== "" && !registry.isShort(v, TEXT_MAX)) {
      return `${what} is not one line of text`;
    }
  }
  if (img.hwid !== null && !registry.isShort(img.hwid, 32)) {
    return `hwid \`${img.hwid}\` is not a HWID`;
  }
  if (img.factory === 0 || img.machine_behaviour === 0) {
    return "factory and machine_behaviour are counted from 1";
  }
  const member = checkMember("", img.image, img.file) ?? checkMedia(img);
  if (member !== null) {
    return member;
  }
  if (img.stamp !== null) {
    const stamp = checkRemote("stamp", img.stamp, STAMP_MAX);
    if (stamp !== null) {
      return stamp;
    }
    if (img.stamp.encoding !== null) {
      return "stamp.encoding: a stamp is served as it is";
    }
  }
  return null;
}

// ---- reading (manifest.rs's `read`, manifest/read.rs's fields)

/** Why a manifest was refused, in `ManifestError`'s words. */
export class ManifestError extends Error {
  override name = "ManifestError";
}

const has = (o: Obj, k: string): boolean => Object.prototype.hasOwnProperty.call(o, k);

const invalid = (at: string, why: string): ManifestError => new ManifestError(`the manifest's ${at}: ${why}`);

/** A JSON object and its place, as the Rust's `Fields` reads it. */
class Fields {
  readonly at: string;
  readonly o: Obj;

  constructor(v: unknown, at: string) {
    if (!isObject(v)) {
      throw invalid(at, "not an object");
    }
    this.at = at;
    this.o = v;
  }

  get(name: string): unknown {
    if (!has(this.o, name)) {
      throw invalid(this.at, `missing field \`${name}\``);
    }
    return this.o[name];
  }

  opt(name: string): unknown {
    const v = has(this.o, name) ? this.o[name] : undefined;
    return v === null ? undefined : v;
  }

  wrong(name: string, what: string): ManifestError {
    return invalid(this.at, `the field \`${name}\` is not ${what}`);
  }

  inner(name: string): string {
    return this.at === "fields" ? name : `${this.at}.${name}`;
  }

  string(name: string): string {
    const v = this.get(name);
    if (typeof v !== "string") {
      throw this.wrong(name, "a string");
    }
    return v;
  }

  stringOrEmpty(name: string): string {
    const v = this.opt(name);
    if (v === undefined) {
      return "";
    }
    if (typeof v !== "string") {
      throw this.wrong(name, "a string");
    }
    return v;
  }

  optString(name: string): string | null {
    const v = this.opt(name);
    if (v === undefined) {
      return null;
    }
    if (typeof v !== "string") {
      throw this.wrong(name, "a string");
    }
    return v;
  }

  /** A whole number of `bits` (32 or 64), as `as_u64` and `try_from` take it. */
  uint(name: string, bits: 32 | 64): number {
    const v = this.get(name);
    const max = bits === 32 ? 0xffff_ffff : 2 ** 64 - 1;
    if (typeof v !== "number" || !Number.isInteger(v) || v < 0 || v > max) {
      throw this.wrong(name, "a whole number in range");
    }
    return v;
  }

  sized(name: string): Sized {
    const f = new Fields(this.get(name), this.inner(name));
    return { size: f.uint("size", 64), sha256: f.string("sha256") };
  }

  remote(name: string): Remote {
    const f = new Fields(this.get(name), this.inner(name));
    return {
      url: f.string("url"),
      encoding: f.optString("encoding"),
      size: f.uint("size", 64),
      sha256: f.string("sha256"),
    };
  }

  optRemote(name: string): Remote | null {
    return this.opt(name) === undefined ? null : this.remote(name);
  }
}

function imageOf(i: number, v: unknown): Image {
  const f = new Fields(v, `images[${i}]`);
  return {
    id: f.string("id"),
    build: f.string("build"),
    product: f.string("product"),
    model: f.string("model"),
    firmware: f.string("firmware"),
    firmware_date: f.stringOrEmpty("firmware_date"),
    board: f.string("board"),
    board_title: f.stringOrEmpty("board_title"),
    hwid: f.optString("hwid"),
    factory: f.uint("factory", 32),
    machine_behaviour: f.uint("machine_behaviour", 32),
    made: f.string("made"),
    image: f.sized("image"),
    file: f.remote("file"),
    stamp: f.optRemote("stamp"),
    notes: notesOf(f.opt("notes")),
    // a manifest's images are of one medium each
    media: [],
    procedure: "",
  };
}

/** An entry's notes as the Rust reads them (`read.rs`): one line of text of at most [[NOTES_MAX]] characters, else
 *  dropped — an addition to /1, never a refusal. */
function notesOf(v: unknown): string {
  return typeof v === "string" && (v === "" || registry.isShort(v, NOTES_MAX)) ? v : "";
}

/** One manifest entry from its JSON value, its fields read as a manifest's are (not checked: `readManifest` checks). */
export const readImage = (v: unknown): Image => imageOf(0, v);

/** `Manifest::from_value`: the fields in the order the Rust reads them. */
function fromValue(v: unknown): Manifest {
  const f = new Fields(v, "fields");
  const schema = f.string("schema");
  const made = f.string("made");
  const p = new Fields(f.get("producer"), f.inner("producer"));
  const producer = { name: p.string("name"), version: p.string("version") };
  const list = f.get("images");
  if (!Array.isArray(list)) {
    throw f.wrong("images", "a list");
  }
  return { schema, made, producer, images: list.map((x, i) => imageOf(i, x)) };
}

/** A JSON text as serde_json reads bytes: UTF-8 exactly, a byte-order mark not skipped. */
function parseJson(bytes: Uint8Array): unknown {
  return JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes));
}

/** `Manifest::read`: a manifest, or a `ManifestError` in the Rust's words. */
export function readManifest(bytes: Uint8Array): Manifest {
  if (bytes.length > MANIFEST_MAX) {
    throw new ManifestError(`the manifest is ${bytes.length} bytes: more than a manifest can be`);
  }
  let v: unknown;
  try {
    v = parseJson(bytes);
  } catch (e) {
    throw new ManifestError(`the manifest is not JSON: ${errorText(e)}`);
  }
  const schema = isObject(v) && typeof v.schema === "string" ? v.schema : null;
  const not = (why: string) => new ManifestError(`not an images manifest (${SCHEMA}): ${why}`);
  if (schema === null) {
    throw not("it has no `schema`");
  }
  if (!schema.startsWith(FAMILY)) {
    throw not(`its schema is \`${schema}\``);
  }
  const major = parseU32(schema.slice(FAMILY.length));
  if (major === null) {
    throw not(`its schema \`${schema}\` has no major version`);
  }
  if (major !== MAJOR) {
    throw new ManifestError(`the manifest is \`${schema}\`; this ngfxe reads \`${SCHEMA}\` (a newer ngfxe reads it)`);
  }
  const m = fromValue(v);
  const seen = new Set<string>();
  for (const img of m.images) {
    const why = checkImage(img);
    if (why !== null) {
      throw invalid(`image \`${img.id}\``, why);
    }
    if (seen.has(img.id)) {
      throw new ManifestError(`the manifest lists \`${img.id}\` twice`);
    }
    seen.add(img.id);
  }
  return m;
}

// ---- the offer (offer.rs)

/** `Ours::of`: the pair an image is judged by, its lay's where it names one. */
export const oursOf = (ours: Ours, img: Image): This => ours.lays?.find((l) => l.procedure === img.procedure) ?? ours;

/** `Row::of`: an image's row; the factory revision decides the fit before the machine behaviour. */
export function rowOf(img: Image, ours: This, local: Local): Row {
  const fit: Fit =
    img.factory !== ours.factory
      ? { kind: "other-factory", theirs: img.factory, ours: ours.factory }
      : img.machine_behaviour !== ours.machine_behaviour
        ? { kind: "other-machine", theirs: img.machine_behaviour, ours: ours.machine_behaviour }
        : { kind: "same" };
  return {
    id: img.id,
    build: img.build,
    product: img.product,
    model: img.model,
    firmware: img.firmware,
    firmware_date: img.firmware_date,
    board: img.board,
    board_title: img.board_title,
    hwid: img.hwid,
    factory: img.factory,
    machine_behaviour: img.machine_behaviour,
    made: img.made,
    size: imageSize(img),
    download: downloadSize(img),
    local,
    fit,
    notes: img.notes,
    ...(img.media.length === 0 ? {} : { media: img.media.length }),
    ...(img.procedure === "" ? {} : { procedure: img.procedure }),
  };
}

/** The hardware revision, for people. */
export const revision = (r: Row): string =>
  r.hwid !== null ? `${r.board} (HWID ${r.hwid})` : `${r.board} (HWID not known)`;

/** The firmware, for people. */
export const firmwareText = (r: Row): string =>
  r.firmware_date === "" ? `V ${r.firmware}` : `V ${r.firmware} (${r.firmware_date})`;

/** What the die cache holds, for people. */
export function state(r: Row): string {
  switch (r.local.kind) {
    case "absent":
      return "not downloaded";
    case "here":
      return "in the cache";
    case "other":
      return "another flash image of this build is in the cache";
  }
}

/** Why it does not fit this ngfxe, for people; null when it does. */
export function note(r: Row): string | null {
  switch (r.fit.kind) {
    case "same":
      return null;
    case "other-factory":
      // one of a lay of its own goes to this ngfxe's own folder
      if (ofOwnLay(r)) {
        return `made by factory revision ${r.fit.theirs}; this ngfxe's is ${r.fit.ours}: it runs, and this ngfxe's factory would make it anew`;
      }
      return `made by factory revision ${r.fit.theirs}; this ngfxe's is ${r.fit.ours} (kept in its own r${r.fit.theirs} folder)`;
    case "other-machine":
      return `made by machine behaviour ${r.fit.theirs}; this ngfxe's is ${r.fit.ours}: it runs, and this ngfxe's factory would make it anew`;
  }
}

/** Whether it fits this ngfxe. */
export const fits = (r: Row): boolean => r.fit.kind === "same";

/** What to offer. */
export function action(r: Row): Action {
  switch (r.local.kind) {
    case "absent":
      return "download";
    case "here":
      return "power-on";
    case "other":
      return "replace";
  }
}

/** A group's heading. */
export const title = (g: Group): string => `${g.model} (${g.product})`;

/** A version's sort key: its numbers (leading ASCII letters dropped), then the text. */
function versionKey(v: string): [number[], string] {
  const digits = v.replace(/^[A-Za-z]+/, "");
  return [digits.split(".").map((p) => parseU32(p) ?? 0xffff_ffff), v];
}

function cmpVersion(a: string, b: string): number {
  const [x, xs] = versionKey(a);
  const [y, ys] = versionKey(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d !== 0) {
      return d < 0 ? -1 : 1;
    }
  }
  if (x.length !== y.length) {
    return x.length < y.length ? -1 : 1;
  }
  return cmpStr(xs, ys);
}

const cmpNum = (a: number, b: number): number => (a === b ? 0 : a < b ? -1 : 1);

/** `offer::offer`: per model, by name; each model's rows by board, firmware, then the newest factory revision and
 *  machine behaviour, then id. */
export function offer(m: Manifest, ours: Ours, local: (img: Image) => Local): Group[] {
  const groups: Group[] = [];
  for (const img of m.images) {
    const row = rowOf(img, oursOf(ours, img), local(img));
    const g = groups.find((x) => x.model === img.model && x.product === img.product);
    if (g) {
      g.rows.push(row);
    } else {
      groups.push({ model: img.model, product: img.product, rows: [row] });
    }
  }
  for (const g of groups) {
    g.rows.sort(
      (a, b) =>
        cmpStr(a.board, b.board) ||
        cmpVersion(a.firmware, b.firmware) ||
        cmpNum(b.factory, a.factory) ||
        cmpNum(b.machine_behaviour, a.machine_behaviour) ||
        cmpStr(a.id, b.id),
    );
  }
  groups.sort((a, b) => cmpStr(a.model, b.model) || cmpStr(a.product, b.product));
  return groups;
}

/** One line about an offer. */
export function summary(groups: Group[]): string {
  const rows = groups.flatMap((g) => g.rows);
  const here = rows.filter((r) => r.local.kind === "here").length;
  const s = (n: number) => (n === 1 ? "" : "s");
  return `${rows.length} image${s(rows.length)} of ${groups.length} model${s(groups.length)}, ${here} in the cache`;
}

/** A size for people: `12.3 MiB`, `512 KiB`, `900 B` (rounded down). */
export function sizeText(n: number): string {
  const KIB = 1024;
  const MIB = 1024 * 1024;
  if (n >= MIB) {
    return `${Math.floor(n / MIB)}.${Math.floor(((n % MIB) * 10) / MIB)} MiB`;
  }
  if (n >= KIB) {
    return `${Math.floor(n / KIB)} KiB`;
  }
  return `${n} B`;
}

/** A download's progress for people: `4.2 of 12.1 MiB (34 %)`. */
export function progressText(done: number, total: number): string {
  const pct = total === 0 ? 0 : Math.min(100, Math.floor((done * 100) / total));
  return `${sizeText(done)} of ${sizeText(total)} (${pct} %)`;
}

// ---- the die cache's layout (cache.rs)

/** What an image, or its row, says of where its die goes. */
interface Placed {
  build: string;
  factory: number;
  procedure?: string;
}

/** The folder an image goes to, below the cache's `dies/`: exactly where the factory would have put it. One judged by
 *  the one pair to its own revision's; one of a lay of its own to the factory's (`rev`, this ngfxe's factory revision),
 *  where the person's own build of the firmware is. */
export function imageDir(img: Placed, rev: number): string {
  return `${img.build}/r${ofOwnLay(img) ? rev : img.factory}`;
}

/** Where its die goes. */
export const imageDie = (img: Placed, rev: number): string => `${imageDir(img, rev)}/final.nor`;

/** Where one of its other media goes: beside its die. */
export const imageMedium = (img: Placed, m: Medium, rev: number): string => `${imageDir(img, rev)}/${m.name}`;

/** Where its stamp goes. */
export const imageStamp = (img: Placed, rev: number): string => `${imageDir(img, rev)}/stamp.json`;

/** Where the translator's profile made for it goes: beside its die, where its phones' sessions look for it. */
export const imageProfile = (img: Placed, rev: number): string => `${imageDir(img, rev)}/dsp-xlat.xlp`;

/** Where its file waits while it comes down. */
export const partialOf = (img: Image): string => `.partial/${fileName(img.id)}.part`;

/** Where the file of one of its other media waits while it comes down. */
export const mediumPartial = (img: Image, m: Medium): string =>
  `.partial/${mediumFileName(img.id, mediumExt(m.name) ?? "")}.part`;

// ---- what came down (verify.rs, gzip.rs)

/** This scope's `crypto.subtle`: there in a secure context only (the types say always). */
function subtleCrypto(): SubtleCrypto | undefined {
  return (globalThis as { crypto?: { subtle?: SubtleCrypto } }).crypto?.subtle;
}

/** Why this scope cannot check an image (`crypto.subtle` exists only in a secure context), or null. */
export function cannotHash(): string | null {
  return subtleCrypto()
    ? null
    : "this page gives no SHA-256 to check an image with (crypto.subtle: a secure context, https or the loopback)";
}

/** The SHA-256 of `b`, lower-case hex (the browser's `crypto.subtle`); throws, in `cannotHash`'s words, where there
 *  is none. */
export async function sha256Hex(b: Uint8Array): Promise<string> {
  const h = await sha256Of(b);
  if (h === null) {
    throw new Error(cannotHash() ?? "no crypto.subtle");
  }
  return h;
}

/** A file these rules read a part at a time and never hold whole: what came down, what it unpacks to. */
export interface Held {
  /** Its size, bytes. */
  size(): Promise<number>;
  /** Its `n` bytes from `at` on, fewer where it ends before. */
  read(at: number, n: number): Promise<Uint8Array>;
  /** Its SHA-256, lower-case hex; throws, in `cannotHash`'s words, where nothing works one out. */
  sha256(): Promise<string>;
}

/** A file filled from its start on. */
export interface Filled extends Held {
  /** Puts `bytes` at its end. */
  add(bytes: Uint8Array): Promise<void>;
}

/** A small file in memory. */
export class InMemory implements Filled {
  private bytes: Uint8Array;

  constructor(bytes: Uint8Array = new Uint8Array(0)) {
    this.bytes = bytes;
  }

  /** What it holds. */
  all(): Uint8Array {
    return this.bytes;
  }

  size(): Promise<number> {
    return Promise.resolve(this.bytes.length);
  }

  read(at: number, n: number): Promise<Uint8Array> {
    return Promise.resolve(this.bytes.subarray(at, at + n));
  }

  sha256(): Promise<string> {
    return sha256Hex(this.bytes);
  }

  add(bytes: Uint8Array): Promise<void> {
    const all = new Uint8Array(this.bytes.length + bytes.length);
    all.set(this.bytes);
    all.set(bytes, this.bytes.length);
    this.bytes = all;
    return Promise.resolve();
  }
}

/** `verify::check`: why `file` is not the one of `size` and `sha256`, or null. */
export async function check(what: string, size: number, sha256: string, file: Held): Promise<string | null> {
  const n = await file.size();
  if (n !== size) {
    return `the ${what} is ${n} bytes; the manifest says ${size}`;
  }
  const got = await file.sha256();
  return got === sha256 ? null : `the ${what}'s SHA-256 is ${got}; the manifest says ${sha256}`;
}

const le32 = (b: Uint8Array, at: number): number =>
  ((b[at] ?? 0) | ((b[at + 1] ?? 0) << 8) | ((b[at + 2] ?? 0) << 16) | ((b[at + 3] ?? 0) << 24)) >>> 0;

let crcTable: Uint32Array | null = null;

/** CRC-32 (a gzip header's CRC-16 is its low half). */
function crc32(b: Uint8Array): number {
  if (crcTable === null) {
    crcTable = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) {
        c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      }
      crcTable[n] = c >>> 0;
    }
  }
  let c = 0xffffffff;
  for (const x of b) {
    c = (crcTable[(c ^ x) & 0xff] ?? 0) ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

/** Why a gzip member does not read (`GzipError`'s words). */
class GzipError extends Error {}

/** Where the DEFLATE stream starts, past the header's optional fields. */
function bodyStart(gz: Uint8Array, end: number): number {
  const flg = gz[3] ?? 0;
  let pos = 10;
  const header = () => new GzipError("the member's header is cut short or its CRC-16 is wrong");
  if (flg & 0x04) {
    if (pos + 2 > gz.length) {
      throw header();
    }
    pos += 2 + ((gz[pos] ?? 0) | ((gz[pos + 1] ?? 0) << 8));
  }
  for (const bit of [0x08, 0x10]) {
    if (flg & bit) {
      if (pos > end) {
        throw header();
      }
      const nul = gz.subarray(pos, end).indexOf(0);
      if (nul < 0) {
        throw header();
      }
      pos += nul + 1;
    }
  }
  if (flg & 0x02) {
    if (pos + 2 > gz.length) {
      throw header();
    }
    const want = (gz[pos] ?? 0) | ((gz[pos + 1] ?? 0) << 8);
    if (want !== (crc32(gz.subarray(0, pos)) & 0xffff)) {
      throw header();
    }
    pos += 2;
  }
  if (pos > end) {
    throw header();
  }
  return pos;
}

/** How much of a member is read at a time. Its header ends within the first piece, though a name in it has no bound. */
const PIECE = 256 * 1024;

/** `gzip::gunzip`: the data of one gzip member, at most `limit` bytes, into `out`. The header and the trailer's claim are
 *  read here, in the Rust's words; the DEFLATE stream is the browser's `DecompressionStream` (which checks the
 *  trailer's CRC-32 and length itself), its output bounded by the claim. A piece is read only as the stream takes it, so
 *  neither side is ever in memory whole. */
export async function gunzip(gz: Held, limit: number, out: Filled): Promise<void> {
  const size = await gz.size();
  if (size < 18) {
    throw new GzipError("too short for a gzip member");
  }
  const end = size - 8;
  const head = await gz.read(0, PIECE);
  if (head[0] !== 0x1f || head[1] !== 0x8b) {
    throw new GzipError("not a gzip member (no 1F 8B)");
  }
  const method = head[2] ?? 0;
  const flg = head[3] ?? 0;
  if (method === 8 && flg & 0xe0) {
    throw new GzipError(`reserved flag bits set (FLG 0x${flg.toString(16).toUpperCase().padStart(2, "0")})`);
  }
  if (method !== 8) {
    throw new GzipError(`compression method ${method}, not DEFLATE`);
  }
  bodyStart(head, Math.min(end, head.length));
  const claimed = le32(await gz.read(end, 8), 4);
  if (claimed > limit) {
    throw new GzipError(`it claims ${claimed} bytes; at most ${limit} are expected`);
  }
  const Decompression = (globalThis as { DecompressionStream?: typeof DecompressionStream }).DecompressionStream;
  if (!Decompression) {
    throw new GzipError("this browser cannot inflate gzip (no DecompressionStream)");
  }
  // what the two files' storage refuses is its own error, not the stream's
  const refused: { why?: unknown } = {};
  const kept = (why: unknown): never => {
    refused.why = why;
    throw why;
  };
  let at = 0;
  const packed = new ReadableStream<Uint8Array<ArrayBuffer>>({
    async pull(c) {
      const piece = await gz.read(at, PIECE).catch(kept);
      at += piece.length;
      if (piece.length > 0) {
        c.enqueue(piece as Uint8Array<ArrayBuffer>);
      }
      if (at >= size || piece.length === 0) {
        c.close();
      }
    },
  });
  let got = 0;
  const reader = packed.pipeThrough(new Decompression("gzip")).getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      if (got + value.length > claimed) {
        void reader.cancel();
        throw new GzipError(`it inflates to ${claimed + 1} bytes; its trailer says ${claimed}`);
      }
      await out.add(value).catch(kept);
      got += value.length;
    }
  } catch (e) {
    if ("why" in refused) {
      void reader.cancel().catch(() => undefined);
      throw refused.why;
    }
    if (e instanceof GzipError) {
      throw e;
    }
    throw new GzipError(`the DEFLATE stream does not decode (${errorText(e)})`);
  }
  if (got !== claimed) {
    throw new GzipError(`it inflates to ${got} bytes; its trailer says ${claimed}`);
  }
}

/** A member opened: the file with its content (`got` itself, or `out` filled), or why there is none. */
export type Opened = { die: Held } | { error: string };

/** `verify::open_image`: the die out of what came down (`got`), unpacked into the empty `out`, or why not. The die itself
 *  is taken only when it is exactly the manifest's (a server that sent the member with `Content-Encoding: gzip`, which
 *  `fetch` honours unasked). */
export const openImage = (img: Image, got: Held, out: Filled): Promise<Opened> =>
  openMember("image file", "die", img.image, img.file, got, out);

/** `verify::open_medium`: one of an image's other media out of what came down for it, checked as the die is. */
export const openMedium = (m: Medium, got: Held, out: Filled): Promise<Opened> =>
  openMember("other medium's file", "other medium", m.image, m.file, got, out);

/** `verify::open_profile`: the translator's profile out of what came down for it, checked as the die is. */
export const openProfile = (p: Profile, got: Held, out: Filled): Promise<Opened> =>
  openMember("profile's file", "profile", p.image, p.file, got, out);

/** A member's content, or why not; the file and what it holds by their names in the words. */
async function openMember(
  fileWords: string,
  imageWords: string,
  image: Sized,
  file: Remote,
  got: Held,
  out: Filled,
): Promise<Opened> {
  const n = await got.size();
  if (n === image.size && n !== file.size && (await got.sha256()) === image.sha256) {
    return { die: got };
  }
  const why = await check(fileWords, file.size, file.sha256, got);
  if (why !== null) {
    return { error: why };
  }
  try {
    await gunzip(got, image.size, out);
  } catch (e) {
    if (!(e instanceof GzipError)) {
      throw e; // the storage's
    }
    return { error: `the image file does not inflate: ${errorText(e)}` };
  }
  const bad = await check(imageWords, image.size, image.sha256, out);
  return bad === null ? { die: out } : { error: bad };
}

/** `stamps_media`: whether a stamp's `die.media` (`named`) lists exactly the media `want`, each by its own name (the last
 *  part of its slot), size and SHA-256. */
function stampsMedia(named: unknown, want: readonly Medium[]): boolean {
  const list: unknown[] = Array.isArray(named) ? named : [];
  const is = (s: unknown, m: Medium): boolean => {
    if (!isObject(s)) return false;
    const slot = typeof s.slot === "string" ? s.slot : "";
    const image = isObject(s.image) ? s.image : {};
    return (
      mediumExt(m.name) === slot.slice(slot.lastIndexOf(".") + 1) &&
      image.size === m.image.size &&
      image.sha256 === m.image.sha256
    );
  };
  return list.length === want.length && want.every((m) => list.some((s) => is(s, m)));
}

/** `verify::check_stamp`: why a factory stamp does not come with `img`, or null. */
export async function checkStamp(img: Image, stamp: Uint8Array): Promise<string | null> {
  if (img.stamp !== null) {
    const bad = await check("stamp", img.stamp.size, img.stamp.sha256, new InMemory(stamp));
    if (bad !== null) {
      return bad;
    }
  }
  const words = (why: string) => `the factory stamp does not describe this image: ${why}`;
  let v: unknown;
  try {
    v = parseJson(stamp);
  } catch (e) {
    return words(`not JSON: ${errorText(e)}`);
  }
  const at = (path: string[]): unknown =>
    path.reduce<unknown>((x, k) => (isObject(x) && has(x, k) ? x[k] : undefined), v);
  const text = (path: string[]): string => {
    const x = at(path);
    return typeof x === "string" ? x : "";
  };
  const num = (path: string[]): number | null => {
    const x = at(path);
    return typeof x === "number" && Number.isInteger(x) && x >= 0 ? x : null;
  };
  if (text(["schema"]) !== STAMP_SCHEMA) {
    return words(`its schema is not ${STAMP_SCHEMA}`);
  }
  const facts: [string, boolean][] = [
    ["build", text(["build"]) === img.build],
    ["factory revision", num(["key", "factory"]) === img.factory],
    ["machine behaviour", num(["key", "machine"]) === img.machine_behaviour],
    ["die's SHA-256", text(["die", "image", "sha256"]) === img.image.sha256],
    ["die's size", num(["die", "image", "size"]) === img.image.size],
    // an image judged by the one pair is held to what it always was: what else its stamp says is the factory's
    ["list of other media", (img.media.length === 0 && !ofOwnLay(img)) || stampsMedia(at(["die", "media"]), img.media)],
  ];
  const bad = facts.find(([, ok]) => !ok);
  return bad ? words(`its ${bad[0]} is not the entry's`) : null;
}

// ---- where the index is (source.rs, http(s) only: a page reads no folder)

/** A registry as configuration names it: its manifest's URL, a folder (which a page cannot read), or why not. */
export type SourceOf = { kind: "http"; manifest: string } | { kind: "folder" } | { kind: "error"; error: string };

/** `Source::parse`. */
export function sourceOf(text: string): SourceOf {
  const t = trim(text);
  if (t === "") {
    return {
      kind: "error",
      error: "no registry is set (NGFXE_IMAGE_SERVER, --server or Settings › Registries…)",
    };
  }
  if (registry.isHttp(t)) {
    if (!allGraphic(t)) {
      return { kind: "error", error: `\`${t}\` is not a URL (a space or a character outside ASCII)` };
    }
    const path = t.split(/[?#]/)[0] ?? t;
    const sep = path.indexOf("://");
    const host = sep < 0 ? "" : path.slice(sep + 3);
    if (host === "" || host.startsWith("/")) {
      return { kind: "error", error: `\`${t}\` names no host` };
    }
    const manifest = asciiLower(path).endsWith(".json")
      ? t
      : path.endsWith("/")
        ? `${path}${registry.INDEX_NAME}`
        : `${path}/${registry.INDEX_NAME}`;
    return { kind: "http", manifest };
  }
  const head = t.slice(0, 7);
  if (/^[\x20-\x7e]{7}$/.test(head) && asciiLower(head) === "file://") {
    return { kind: "folder" };
  }
  if (t.includes("://")) {
    return {
      kind: "error",
      error: `\`${t}\`: a registry is an http:// or https:// URL, a file:// URL or a folder`,
    };
  }
  return { kind: "folder" };
}

/** `Source::fallback` for a server: a folder's `manifest.json` beside its `registry.json`, read when no index is there;
 *  null for an index named by its own `.json`. */
export function fallbackOf(index: string): string | null {
  const tail = `/${registry.INDEX_NAME}`;
  return index.endsWith(tail) ? `${index.slice(0, -tail.length)}/${MANIFEST_NAME}` : null;
}

/** `Source::resolve` for a server: a reference the manifest at `manifest` holds, as a URL, or why not. */
export function resolve(manifest: string, reference: string): { url: string } | { error: string } {
  if (!registry.isUrl(reference)) {
    return { error: `\`${reference}\` is not a reference a manifest may hold` };
  }
  if (registry.isHttp(reference)) {
    return { url: reference };
  }
  const path = manifest.split(/[?#]/)[0] ?? manifest;
  const slash = path.lastIndexOf("/");
  return { url: `${slash < 0 ? path : path.slice(0, slash + 1)}${reference}` };
}

// ---- what a source offers (listing.rs): a registry's flash images, or a manifest as it is

/** The kind of a die of one medium. */
export const KIND = "flash-image/1";
/** The kind of a die laid by a procedure with a pair of its own, with its other media where it has any, read by a page
 *  that runs its lay. */
export const KIND_MEDIA = "flash-image/2";

/** The kinds a reader reads (`Reads::kinds`). */
const kindsOf = (reads: Reads): string[] => (reads.lays.length === 0 ? [KIND] : [KIND, KIND_MEDIA]);

/** What a source offers (`Listing`). */
export interface Listing {
  manifest: Manifest;
  /** The registry's index when the source is one. */
  index: registry.Index | null;
  /** What was skipped, and why. */
  skipped: string[];
}

/** `Listing::parts`: the parts still to read, those that may hold flash images `reads` reads. */
export const partsOf = (l: Listing, reads: Reads): registry.PartRef[] =>
  l.index === null ? [] : l.index.parts.filter((p) => registry.mayHold(p, kindsOf(reads)));

/** A `data` field that is a string, or the words (thrown). */
function dataText(d: Record<string, unknown>, name: string, required: boolean): string {
  const v = Object.prototype.hasOwnProperty.call(d, name) && d[name] !== null ? d[name] : undefined;
  if (v === undefined) {
    if (required) {
      throw new registry.Why(`missing field \`data.${name}\``);
    }
    return "";
  }
  if (typeof v !== "string") {
    throw new registry.Why(`the field \`data.${name}\` is not text`);
  }
  return v;
}

/** A `data` field that is a whole number from 0 to 2^32 - 1, or the words (thrown). */
function dataNumber(d: Record<string, unknown>, name: string): number {
  const v = Object.prototype.hasOwnProperty.call(d, name) && d[name] !== null ? d[name] : undefined;
  if (v === undefined) {
    throw new registry.Why(`missing field \`data.${name}\``);
  }
  if (typeof v !== "number" || !Number.isInteger(v) || v < 0 || v > 0xffff_ffff) {
    throw new registry.Why(`the field \`data.${name}\` is not a whole number`);
  }
  return v;
}

/** A file as a manifest's `Remote`: its first place, the rest its mirrors. */
function remoteOf(f: registry.File, encoding: string | null): Remote {
  const p = registry.places(f);
  return { url: p[0] ?? "", encoding, size: f.size, sha256: f.sha256, mirrors: p.slice(1) };
}

/** `media_of`: a [[KIND_MEDIA]] entry's other media (none or more) and its lay, or why not (thrown as words). A file of a role it does
 *  not know is left out where it is marked optional, and refuses the entry where it is not. */
function mediaOf(e: registry.Entry, lays: readonly Lay[]): { media: Medium[]; procedure: string } {
  for (const [i, f] of e.files.entries()) {
    const known = i === 0 || f.role === "image" || f.role === "medium" || f.role === "stamp";
    if (known && f.optional) {
      throw new registry.Why(`its \`${f.role}\` is marked optional: a die is never laid without it`);
    }
    if (i > 0 && f.role === "image") {
      throw new registry.Why("it has more than one `image`");
    }
    if (!known && !f.optional) {
      throw new registry.Why(`it needs a file of role \`${f.role}\`, which this ngfxe does not know`);
    }
  }
  const media = e.files
    .filter((f) => f.role === "medium")
    .map((f) => {
      if (f.unpacked === null || f.encoding !== GZIP) {
        throw new registry.Why(`its medium \`${f.name}\` is not one gzip member (\`encoding\` \`gzip\`)`);
      }
      return {
        name: f.name,
        image: { size: f.unpacked.size, sha256: f.unpacked.sha256 },
        file: remoteOf(f, GZIP),
      };
    });
  const procedure = dataText(e.data, "procedure", true);
  if (!lays.some((l) => l.procedure === procedure)) {
    throw new registry.Why(`its lay \`${procedure}\` is none this ngfxe runs`);
  }
  return { media, procedure };
}

/** `profile_of`: the translator's profile an entry brings, its one file of role `profile` marked optional; none for any
 *  other, and the die is as good without. */
function profileOf(e: registry.Entry): Profile | undefined {
  const [f, ...more] = e.files.filter((x) => x.role === "profile");
  if (f === undefined || more.length > 0 || !f.optional || f.encoding !== GZIP || f.unpacked === null) {
    return undefined;
  }
  const p = { image: { size: f.unpacked.size, sha256: f.unpacked.sha256 }, file: remoteOf(f, GZIP) };
  return checkProfile(p) === null ? p : undefined;
}

/** `flash_image`: an entry as an image, or why not (thrown as words). */
export function flashImage(e: registry.Entry, reads: Reads): Image {
  const { version, lays } = reads;
  const kind = registry.kindOf(e.kind);
  const ofMedia = kind?.major === 2 && lays.length > 0;
  if (kind?.name !== "flash-image" || (kind.major !== 1 && !ofMedia)) {
    throw new registry.Why(`\`${e.kind}\` is a kind this ngfxe does not read`);
  }
  if (e.requires.ngfxe !== "") {
    const want = registry.versionOf(e.requires.ngfxe);
    const have = registry.versionOf(version);
    const newer =
      want !== null &&
      (have === null ||
        want[0] > have[0] ||
        (want[0] === have[0] && (want[1] > have[1] || (want[1] === have[1] && want[2] > have[2]))));
    if (newer) {
      throw new registry.Why(`needs ngfxe ${e.requires.ngfxe} or later`);
    }
  }
  const image = e.files[0];
  if (image?.role !== "image") {
    throw new registry.Why("its first file is not its `image`");
  }
  if (image.unpacked === null || image.encoding !== GZIP) {
    throw new registry.Why("its `image` is not one gzip member (`encoding` `gzip`)");
  }
  const stamps = e.files.filter((f) => f.role === "stamp");
  if (stamps.length > 1) {
    throw new registry.Why("it has more than one `stamp`");
  }
  const stamp = stamps[0] ?? null;
  if (stamp !== null && stamp.encoding !== "") {
    throw new registry.Why("its `stamp` is encoded: a stamp is served as it is");
  }
  const d = e.data;
  const { media, procedure } = ofMedia ? mediaOf(e, lays) : { media: [], procedure: "" };
  const product = dataText(d, "product", true);
  if (e.requires.products.length === 0) {
    throw new registry.Why("its `requires.products` names no product");
  }
  const hv = Object.prototype.hasOwnProperty.call(d, "hwid") ? d.hwid : undefined;
  if (hv !== undefined && hv !== null && typeof hv !== "string") {
    throw new registry.Why("the field `data.hwid` is not text");
  }
  const build = dataText(d, "build", true);
  const model = dataText(d, "model", true);
  const firmware = dataText(d, "firmware", true);
  const firmware_date = dataText(d, "firmware_date", false);
  const board = dataText(d, "board", true);
  const board_title = dataText(d, "board_title", false);
  const factory = dataNumber(d, "factory");
  const machine_behaviour = dataNumber(d, "machine_behaviour");
  const made = dataText(d, "made", false);
  const first = e.description.split("\n")[0] ?? "";
  const profile = profileOf(e);
  const img: Image = {
    id: e.id,
    build,
    product,
    model,
    firmware,
    firmware_date,
    board,
    board_title,
    hwid: typeof hv === "string" ? hv : null,
    factory,
    machine_behaviour,
    made,
    image: { size: image.unpacked.size, sha256: image.unpacked.sha256 },
    file: remoteOf(image, GZIP),
    stamp: stamp === null ? null : remoteOf(stamp, null),
    notes: first === "" || registry.isShort(first, NOTES_MAX) ? first : "",
    media,
    procedure,
    ...(profile === undefined ? {} : { profile }),
  };
  const why = checkImage(img);
  if (why !== null) {
    throw new registry.Why(why);
  }
  return img;
}

/** Each entry as an image, or a skip. */
function take(l: Listing, entries: registry.Entry[], reads: Reads): void {
  for (const e of entries) {
    try {
      l.manifest.images.push(flashImage(e, reads));
    } catch (why) {
      l.skipped.push(`${e.id}: ${errorText(why)}`);
    }
  }
}

/** `listing::read`: what a source published, an index of the registry's family, else a manifest (thrown as a
 *  `ManifestError` or a `RegistryError` in the Rust's words). */
export function readListing(bytes: Uint8Array, reads: Reads): Listing {
  let parsed: unknown;
  try {
    parsed = parseJson(bytes);
  } catch {
    // not JSON: the manifest's reader says so
  }
  const schema = isObject(parsed) && typeof parsed.schema === "string" ? parsed.schema : "";
  if (!schema.startsWith(registry.FAMILY)) {
    return { manifest: readManifest(bytes), index: null, skipped: [] };
  }
  const read = registry.readIndex(bytes, parsed);
  const p = read.index.producer;
  const l: Listing = {
    manifest: {
      schema: SCHEMA,
      made: read.index.updated,
      producer: { name: p?.name ?? "", version: p?.version ?? "" },
      images: [],
    },
    index: read.index,
    skipped: [...read.skipped],
  };
  take(l, read.index.entries, reads);
  return l;
}

/** `folder_of`: the folder a URL is in, with its `/`. */
export function folderOf(url: string): string {
  const hostAt = registry.isHttp(url) ? url.indexOf("://") + 3 : 0;
  const slash = url.slice(hostAt).lastIndexOf("/");
  if (slash >= 0) {
    return url.slice(0, hostAt + slash + 1);
  }
  return hostAt > 0 ? `${url}/` : "";
}

/** `listing::add_part`: a part (`bytes` as they came) the index names into the listing; null, or the refusal's words
 *  (the listing as it was). */
export async function addPart(
  l: Listing,
  part: registry.PartRef,
  bytes: Uint8Array,
  reads: Reads,
): Promise<string | null> {
  if (l.index === null) {
    return "a manifest has no parts";
  }
  const read: registry.Read = { index: l.index, skipped: [] };
  const from = l.index.entries.length;
  try {
    registry.readPart(bytes, await sha256Hex(bytes), part, read);
  } catch (e) {
    l.index.entries.length = from;
    return errorText(e);
  }
  const base = folderOf(part.url);
  for (const e of l.index.entries.slice(from)) {
    for (const f of [...e.files, ...e.previews]) {
      if (f.path !== "") {
        f.path = `${base}${f.path}`;
      }
      f.urls = f.urls.map((u) => (registry.isHttp(u) ? u : `${base}${u}`));
    }
  }
  l.skipped.push(...read.skipped);
  take(l, l.index.entries.slice(from), reads);
  return null;
}
