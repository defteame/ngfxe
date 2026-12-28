// SPDX-License-Identifier: MPL-2.0
// How a scene reads what a phone keeps, by the formats' own descriptions and none of the app's code: a record of the
// kept memory's journal (`ngfxe_app_shell::journal`) and a DiskOnChip's file (docs/formats/diskonchip.md). In Node
// (`reads()`), in a page or in a worker (`READS`, a script that gives the same).

/** The readers:
 *  - `record(b)`: a journal's file `b`: null where it holds no whole record, else its kind, its number (`seq`), the
 *    memory's length and the digest of the one die it is for (`only`, null for any), each of its `blocks` (where it goes,
 *    where it lies in `b`, its size), the files it has whole (`kept`), the file it needs (`needs`: its path, its length
 *    as `at` and its last eight bytes as `after`; null for none) and what it adds to others (`added`, each with its
 *    bytes); `parsed(b)`: that of one known to be whole;
 *  - `fits(file, a)`: whether `file` is the one `a` (`needs`, one of `added`) was made for;
 *  - `chip(b)`: a DiskOnChip's file `b`: null where it is none or its first part does not hold, else the chip's contents
 *    (`block(n)`, null where it is erased; `raw()`, all of them), where the last addition that holds ends (`end`) with
 *    the check there, and each addition's count of blocks and its length;
 *  - `more(blocks, check)`: an addition of `blocks` (each its number and its bytes) behind a part with that check, and
 *    its own. */
export function reads() {
  // a block: 64 pages of 512 bytes and their 16 spare ones
  const BLOCK = 33_792;
  const view = (b) => new DataView(b.buffer, b.byteOffset, b.byteLength);
  const same = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);
  const parsed = (b) => {
    const body = b.length - 32;
    const v = view(b);
    const kind = String.fromCharCode(...b.subarray(0, 4));
    if (!/^NGJ[234]$/.test(kind)) throw new Error("a record " + kind);
    const [len, size, count] = [Number(v.getBigUint64(12, true)), v.getUint32(20, true), v.getUint32(24, true)];
    if (size === 0) throw new Error("a record of blocks of no bytes");
    const only = [...b.subarray(32, 64)].map((x) => x.toString(16).padStart(2, "0")).join("");
    let at = 64 + 4 * count;
    const blocks = [];
    for (let k = 0; k < count; k++) {
      const start = v.getUint32(64 + 4 * k, true) * size;
      const n = Math.min(start + size, len) - start;
      blocks.push([start, at, n]);
      at += n;
    }
    const path = (from, to) => new TextDecoder().decode(b.subarray(from, to));
    const kept = {};
    for (let k = 0; k < v.getUint32(28, true); k++) {
      const from = at + 8 + v.getUint32(at, true);
      const to = from + v.getUint32(at + 4, true);
      kept[path(at + 8, from)] = b.subarray(from, to);
      at = to;
    }
    const added = [];
    if (kind !== "NGJ2") {
      const n = v.getUint32(at, true);
      at += 4;
      for (let k = 0; k < n; k++) {
        const from = at + 24 + v.getUint32(at, true);
        const to = from + v.getUint32(at + 4, true);
        const [start, after] = [Number(v.getBigUint64(at + 8, true)), b.slice(at + 16, at + 24)];
        added.push({ path: path(at + 24, from), at: start, after, bytes: b.subarray(from, to) });
        at = to;
      }
    }
    if (at !== body) throw new Error("a record of " + b.length + " bytes that ends at " + at);
    const needs = kind === "NGJ4" ? added.shift() : null;
    const seq = Number(v.getBigUint64(4, true));
    return { kind, seq, len, only: /^0+$/.test(only) ? null : only, blocks, kept, needs, added };
  };
  const record = async (b) => {
    if (b === null || b.length < 96) return null;
    const body = b.length - 32;
    const sum = new Uint8Array(await crypto.subtle.digest("SHA-256", b.subarray(0, body)));
    return same(sum, b.subarray(body)) ? parsed(b) : null;
  };
  const fits = (file, a) => file !== null && file.length >= a.at && same(file.subarray(a.at - 8, a.at), a.after);
  // FNV-1a-64, its two halves apart
  const fnv = ([hi, lo], b) => {
    for (let i = 0; i < b.length; i++) {
      lo = (lo ^ b[i]) >>> 0;
      const low = lo * 0x1b3;
      hi = (hi * 0x1b3 + Math.floor(low / 0x100000000) + ((lo << 8) >>> 0)) >>> 0;
      lo = low >>> 0;
    }
    return [hi, lo];
  };
  const bytes = ([hi, lo]) => {
    const b = new Uint8Array(8);
    view(b).setUint32(0, lo, true);
    view(b).setUint32(4, hi, true);
    return b;
  };
  const chip = (b) => {
    if (b === null || b.length < 28 || String.fromCharCode(...b.subarray(0, 8)) !== "NGFXDISK") return null;
    const v = view(b);
    const total = v.getUint32(12, true);
    if (v.getUint32(8, true) !== 1 || (total !== 2048 && total !== 4096)) return null;
    // the blocks listed from `at` on, `n` of them, and where they end
    const listed = (at, n) => {
      const out = [];
      for (let k = 0; k < n; k++) {
        if (at + 4 > b.length) return null;
        const x = v.getUint32(at, true);
        at += 4;
        const erased = x >>> 31 === 1;
        if (!erased && at + BLOCK > b.length) return null;
        out.push([x & 0x7fffffff, erased ? null : b.subarray(at, at + BLOCK)]);
        if (!erased) at += BLOCK;
      }
      return { out, at };
    };
    const now = new Map();
    const lay = (l) => {
      for (const [n, x] of l.out) now.set(n, x);
    };
    const made = listed(20, v.getUint32(16, true));
    if (made === null || made.at + 8 > b.length) return null;
    let check = fnv([0xcbf29ce4, 0x84222325], b.subarray(0, made.at));
    if (!same(bytes(check), b.subarray(made.at, made.at + 8))) return null;
    lay(made);
    let end = made.at + 8;
    const additions = [];
    for (;;) {
      if (end + 12 > b.length) break;
      const l = listed(end + 4, v.getUint32(end, true));
      if (l === null || l.at + 8 > b.length || l.out.some(([n]) => n >= total)) break;
      const next = fnv(check, b.subarray(end, l.at));
      if (!same(bytes(next), b.subarray(l.at, l.at + 8))) break;
      lay(l);
      additions.push({ blocks: l.out.length, bytes: l.at + 8 - end });
      [check, end] = [next, l.at + 8];
    }
    const raw = () => {
      const out = new Uint8Array(total * BLOCK).fill(0xff);
      for (const [n, x] of now) if (x !== null) out.set(x, n * BLOCK);
      return out;
    };
    return { blocks: total, block: (n) => now.get(n) ?? null, raw, end, check, additions };
  };
  const more = (blocks, check) => {
    const out = new Uint8Array(4 + blocks.length * (4 + BLOCK) + 8);
    const v = view(out);
    v.setUint32(0, blocks.length, true);
    blocks.forEach(([n, x], k) => {
      v.setUint32(4 + k * (4 + BLOCK), n, true);
      out.set(x, 8 + k * (4 + BLOCK));
    });
    const next = fnv(check, out.subarray(0, out.length - 8));
    out.set(bytes(next), out.length - 8);
    return { bytes: out, check: next };
  };
  return { parsed, record, fits, chip, more };
}

export const READS = `(${String(reads)})()`;
