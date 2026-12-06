// SPDX-License-Identifier: MPL-2.0
// A drop goes by what it holds, not where it lands (a JAR dropped on the running phone is content, never firmware):
// - content (what `ngfxe_content::sniff` reads: a JAR and its JAD, a picture, a MIDI or Nokia tone, AMR speech, a
//   vCard, a vCalendar) goes to the running phone's install queue, whose own check decides the rest;
// - a skin (a `.ngfxe-skin`, or a folder with `skin.json` at its root) is imported as a skin;
// - anything else (a flash image, a die cache, a phone folder) goes to the phone list as firmware.
//
// The check is for routing only: the extension first (the core's `CONTENT_EXTS`, `FIRMWARE_EXTS`), else the first bytes
// as `ngfxe_content::sniff` reads them. A zip holding a phone folder's medium (`<folder>/media/<file>.nor`: an exported
// phone under any name) goes to the phone list, though its first bytes are a JAR's. A dropped folder is firmware whole,
// its files with their paths. Before the drop the browser tells only the items' kinds and types: `guessDrag` reads
// those for the overlay's words.

import { CONTENT_EXTS, FIRMWARE_EXTS, type DragGuess } from "@ngfxe/core";

import type { ImportFile } from "../../core/types";
import { extOf, walkEntries } from "../../core/files";

/** What a dropped thing is, for routing. */
type Routed = "content" | "firmware";

/** The bytes the check reads of a file whose name says nothing. */
export const HEAD = 4096;

function startsWith(b: Uint8Array, magic: readonly number[] | string): boolean {
  const m = typeof magic === "string" ? Array.from(magic, (c) => c.charCodeAt(0)) : magic;
  return b.length >= m.length && m.every((x, i) => b[i] === x);
}

/** ASCII white space as Rust's `is_ascii_whitespace` has it. */
const WHITE = [0x20, 0x09, 0x0a, 0x0c, 0x0d];

/** `BEGIN:<what>` after a byte-order mark and white space, any case (`ngfxe_content::versit::is_begin`). */
function isBegin(b: Uint8Array, what: string): boolean {
  let i = startsWith(b, [0xef, 0xbb, 0xbf]) ? 3 : 0;
  while (i < b.length && WHITE.includes(b[i] ?? 0)) i++;
  const want = `BEGIN:${what}`;
  if (b.length - i < want.length) return false;
  return Array.from(want).every((c, k) => String.fromCharCode(b[i + k] ?? 0).toUpperCase() === c);
}

/** Whether the bytes read as a JAD: a `MIDlet-` attribute only a descriptor has (`ngfxe_content`'s `looks_like_jad`:
 *  the JAR's URL, or a name and a first MIDlet; a manifest is not one). */
function looksLikeJad(b: Uint8Array): boolean {
  const text = new TextDecoder("utf-8", { fatal: false }).decode(b);
  if (text.startsWith("Manifest-Version")) return false;
  const has = (attr: string) => new RegExp(`^${attr}\\s*:`, "m").test(text);
  return has("MIDlet-Jar-URL") || (has("MIDlet-Name") && has("MIDlet-1"));
}

/** What a file's first bytes say it is (`ngfxe_content::sniff`'s content kinds, AMR among them). */
function sniffHead(b: Uint8Array): Routed {
  const content =
    startsWith(b, "PK\x03\x04") ||
    startsWith(b, "PK\x05\x06") ||
    startsWith(b, [0xff, 0xd8, 0xff]) ||
    startsWith(b, "GIF87a") ||
    startsWith(b, "GIF89a") ||
    startsWith(b, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) ||
    (startsWith(b, "BM") && b.length >= 26) ||
    startsWith(b, "MThd") ||
    startsWith(b, "#!AMR\n") ||
    startsWith(b, "#!AMR-WB\n") ||
    (b.length >= 4 && startsWith(b, [0x02, 0x4a, 0x3a])) ||
    isBegin(b, "VCARD") ||
    isBegin(b, "VCALENDAR") ||
    looksLikeJad(b);
  return content ? "content" : "firmware";
}

/** A file's first bytes (none where the browser will not read them: the name decides then). */
async function headOf(file: Blob): Promise<Uint8Array> {
  try {
    return new Uint8Array(await file.slice(0, HEAD).arrayBuffer());
  } catch {
    return new Uint8Array();
  }
}

/** The names in a zip's central directory, read from the file's end (the end record in the last 64 KiB + 22 bytes, then
 *  the directory; APPNOTE 6.3.10 §4.3.12, §4.3.16); none where the file is no whole zip or cannot be read. */
async function zipNames(file: Blob): Promise<string[]> {
  try {
    const tailLen = Math.min(file.size, 0xffff + 22);
    const tail = new Uint8Array(await file.slice(file.size - tailLen).arrayBuffer());
    const t = new DataView(tail.buffer);
    let end = -1;
    for (let i = tail.length - 22; i >= 0; i--) {
      if (t.getUint32(i, true) === 0x06054b50) {
        end = i;
        break;
      }
    }
    if (end < 0) return [];
    const count = t.getUint16(end + 10, true);
    const size = t.getUint32(end + 12, true);
    const at = t.getUint32(end + 16, true);
    if (at + size > file.size) return [];
    const dir = new Uint8Array(await file.slice(at, at + size).arrayBuffer());
    const d = new DataView(dir.buffer);
    const names: string[] = [];
    let p = 0;
    for (let k = 0; k < count && p + 46 <= dir.length; k++) {
      if (d.getUint32(p, true) !== 0x02014b50) break;
      const n = d.getUint16(p + 28, true);
      names.push(new TextDecoder().decode(dir.subarray(p + 46, p + 46 + n)));
      p += 46 + n + d.getUint16(p + 30, true) + d.getUint16(p + 32, true);
    }
    return names;
  } catch {
    return [];
  }
}

/** A phone folder's medium in a zip (`<folder>/media/<file>.nor`, the folder at the root): what *Export phone instance*
 *  writes, and how the core's import knows a phone's zip (`ngfxe_app_shell::zip::instance`). */
const PHONE_MEDIUM = /^[^/]+\/media\/[^/]+\.nor$/i;

/** What a dropped file is: by its extension, else a zip holding a phone folder's medium, else its first bytes. */
export async function routeOf(file: File): Promise<Routed> {
  const ext = extOf(file.name);
  if (CONTENT_EXTS.includes(ext)) return "content";
  if (FIRMWARE_EXTS.includes(ext)) return "firmware";
  const head = await headOf(file);
  if (startsWith(head, "PK\x03\x04") && (await zipNames(file)).some((n) => PHONE_MEDIUM.test(n))) return "firmware";
  return sniffHead(head);
}

/** A drop, routed: files for the install queue, files and folders for the phone list, and skins to import (each with
 *  its path in the drop). */
export interface DropPlan {
  content: File[];
  firmware: ImportFile[];
  skins: ImportFile[];
}

/** A skin's file: imported as a skin wherever it is dropped, whatever picker chose it. */
export function isSkinFile(name: string): boolean {
  return extOf(name) === "ngfxe-skin";
}

/** Routes a drop's entries (folders walked, whole to the phone list) and loose files. */
export async function planDrop(entries: FileSystemEntry[], loose: ImportFile[]): Promise<DropPlan> {
  const plan: DropPlan = { content: [], firmware: [], skins: [] };
  const file = async (f: ImportFile) => {
    if (isSkinFile(f.path)) plan.skins.push(f);
    else if ((await routeOf(f.file)) === "content") plan.content.push(f.file);
    else plan.firmware.push(f);
  };
  for (const e of entries) {
    const files = await walkEntries([e]);
    // a folder with `skin.json` (or a retired `skin.toml`: the import says why not) at its root is a skin, else
    // firmware whole
    const top = e.fullPath.replace(/^\/+/, "");
    if (e.isDirectory && files.some((f) => f.path === `${top}/skin.json` || f.path === `${top}/skin.toml`))
      plan.skins.push(...files);
    else if (e.isDirectory) plan.firmware.push(...files);
    else for (const f of files) await file(f);
  }
  for (const f of loose) await file(f);
  return plan;
}

/** What a drag holds as far as the browser tells before the drop (kinds and types, never names or bytes): content by
 *  type, or unknown. The protocol's own (`DragGuess`), which a host that sees the names reports for drags over its
 *  window. */
export type { DragGuess };

/** The types browsers give the content kinds (from the platform's own table). */
const CONTENT_TYPES = [
  /^image\/(jpeg|pjpeg|gif|png|bmp|x-bmp|x-ms-bmp|vnd\.wap\.wbmp)$/,
  /^audio\/(midi|mid|x-midi|amr|amr-wb)$/,
  /^text\/(vcard|x-vcard|directory|calendar|x-vcalendar|vnd\.sun\.j2me\.app-descriptor)$/,
  /^application\/(java-archive|x-java-archive|x-jar)$/,
];

/** The drag's guess from its items. */
export function guessDrag(dt: DataTransfer | null): DragGuess {
  const items = Array.from(dt?.items ?? []).filter((i) => i.kind === "file");
  const known = items.length > 0 && items.every((i) => CONTENT_TYPES.some((t) => t.test(i.type)));
  return known ? "content" : "unknown";
}
