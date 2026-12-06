// SPDX-License-Identifier: MPL-2.0
// Text as Rust's `str` sees it, where JavaScript's own string methods see something else: white space as `str::trim`
// takes it, characters counted by code point, a control character as `char::is_control` tells one, lengths in UTF-8
// bytes, order by code point, a number as `str::parse` reads it and a string as `{:?}` writes it. The browser's twins
// of ngfxe-images (./rules.ts) and ngfxe-registry (./registry.ts) both read through this file, with the two small
// helpers their readers share: a JSON value that is an object, and a thrown reason's text.

/** Unicode's White_Space (what Rust's `str::trim` removes; JavaScript's `trim` removes another set). */
const WHITE = new Set([
  0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x20, 0x85, 0xa0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005, 0x2006,
  0x2007, 0x2008, 0x2009, 0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000,
]);

/** The characters of `s` as code points (`str::chars`), not UTF-16 units. */
export const codePoints = (s: string): number[] => Array.from(s, (c) => c.codePointAt(0) ?? 0);

/** `char::is_control`: Unicode's Cc. */
export const isControl = (cp: number): boolean => cp <= 0x1f || (cp >= 0x7f && cp <= 0x9f);

/** The UTF-8 bytes of `s` (`str::as_bytes`). */
export const utf8 = (s: string): Uint8Array => new TextEncoder().encode(s);

/** `str::trim`. */
export function trim(s: string): string {
  const cps = codePoints(s);
  let a = 0;
  let b = cps.length;
  while (a < b && WHITE.has(cps[a] ?? 0)) {
    a++;
  }
  while (b > a && WHITE.has(cps[b - 1] ?? 0)) {
    b--;
  }
  return String.fromCodePoint(...cps.slice(a, b));
}

/** Every byte a printable ASCII character but the space. */
export const allGraphic = (s: string): boolean => Array.from(utf8(s)).every((c) => c >= 0x21 && c <= 0x7e);

/** ASCII lower case only (`to_ascii_lowercase`). */
export const asciiLower = (s: string): string => s.replace(/[A-Z]/g, (c) => c.toLowerCase());

/** `str::cmp`: by code point (UTF-8's byte order), not by UTF-16 unit. */
export function cmpStr(a: string, b: string): number {
  const x = codePoints(a);
  const y = codePoints(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d !== 0) {
      return d < 0 ? -1 : 1;
    }
  }
  return x.length === y.length ? 0 : x.length < y.length ? -1 : 1;
}

/** `str::parse::<u32>`: an optional `+`, digits, at most 2^32 - 1. */
export function parseU32(s: string): number | null {
  const m = /^\+?([0-9]+)$/.exec(s);
  if (!m) {
    return null;
  }
  const n = Number(m[1]);
  return n <= 0xffff_ffff ? n : null;
}

/** Rust's `{:?}` of a string. */
export function debugStr(s: string): string {
  let out = '"';
  for (const c of s) {
    const cp = c.codePointAt(0) ?? 0;
    if (c === '"' || c === "\\") {
      out += `\\${c}`;
    } else if (c === "\n") {
      out += "\\n";
    } else if (c === "\r") {
      out += "\\r";
    } else if (c === "\t") {
      out += "\\t";
    } else if (c === "\0") {
      out += "\\0";
    } else if (isControl(cp)) {
      out += `\\u{${cp.toString(16)}}`;
    } else {
      out += c;
    }
  }
  return `${out}"`;
}

/** A JSON object's fields. */
export type Obj = Record<string, unknown>;

/** Whether a JSON value is an object (not `null`, not a list). */
export const isObject = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);

export { errorText } from "@ngfxe/host-web/text";
