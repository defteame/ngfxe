// SPDX-License-Identifier: MPL-2.0
// Tests of the scenes' readers of a phone's kept memory (kept-reads.mjs) over files made here by the formats'
// descriptions: a journal's records of each kind, whole and cut short, and a DiskOnChip's file with its additions, as far
// as they hold. The script for a page (`READS`) gives the same readers.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

import { READS, reads } from "./kept-reads.mjs";

const { chip, fits, more, record } = reads();
const u32 = (n) => Buffer.from(Uint32Array.of(n).buffer);
const u64 = (n) => Buffer.from(BigUint64Array.of(BigInt(n)).buffer);
const all = (...parts) => new Uint8Array(Buffer.concat(parts));

/** FNV-1a-64 by the description's own arithmetic. */
const fnv = (h, b) => b.reduce((h, x) => ((h ^ BigInt(x)) * 0x100000001b3n) & 0xffffffffffffffffn, h);
const OFFSET = 0xcbf29ce484222325n;

const BLOCK = 33_792;
const block = (fill) => Buffer.alloc(BLOCK, fill);

/** A chip of 2,048 blocks made with block 3 and block 7, then one addition: 3 changed, 7 erased, 9 new. */
function disk() {
  const made = all(Buffer.from("NGFXDISK"), u32(1), u32(2048), u32(2), u32(3), block(0x33), u32(7), block(0x77));
  const first = fnv(OFFSET, made);
  const change = all(u32(3), u32(3), block(0x34), u32(0x80000007), u32(9), block(0x99));
  const second = fnv(first, change);
  return { file: all(made, u64(first), change, u64(second)), first: made.length + 8, change: change.length + 8 };
}

test("a DiskOnChip's file is read with the additions that hold", () => {
  const { file, first, change } = disk();
  const c = chip(file);
  assert.equal(c.blocks, 2048);
  assert.deepEqual([c.block(3)[0], c.block(7), c.block(9)[0], c.block(10)], [0x34, null, 0x99, null]);
  assert.deepEqual([c.end, c.additions], [file.length, [{ blocks: 3, bytes: change }]]);
  const raw = c.raw();
  assert.equal(raw.length, 2048 * BLOCK);
  assert.deepEqual(
    [3, 7, 9, 2047].map((n) => raw[n * BLOCK + 5]),
    [0x34, 0xff, 0x99, 0xff],
  );
  // cut short in its addition: the chip as made
  const cut = chip(file.subarray(0, file.length - 1));
  assert.deepEqual([cut.end, cut.additions, cut.block(3)[0], cut.block(7)[0]], [first, [], 0x33, 0x77]);
  // in what it was made with: no chip
  assert.equal(chip(file.subarray(0, first - 1)), null);
  const other = file.slice();
  other[40] ^= 1;
  assert.equal(chip(other), null);
  assert.deepEqual([chip(null), chip(new Uint8Array(BLOCK))], [null, null]);
});

test("an addition of blocks as they are leaves the chip's contents alone", () => {
  const { file } = disk();
  const c = chip(file);
  const a = more(
    [3, 9].map((n) => [n, c.block(n)]),
    c.check,
  );
  const now = chip(all(file, a.bytes));
  assert.deepEqual([now.additions.length, now.end], [2, file.length + a.bytes.length]);
  assert.deepEqual(now.check, a.check);
  assert.ok(Buffer.from(now.raw()).equals(Buffer.from(c.raw())));
});

/** A record of `kind` for a memory of 10 bytes in blocks of 4: the last, short one, the clock, and `adds`. */
function written(kind, adds) {
  const files = [u32(7), u32(2), Buffer.from("rtc.txtab")];
  const added = adds.flatMap(([path, at, after, bytes]) => [
    ...[u32(path.length), u32(bytes.length), u64(at), Buffer.from(after)],
    ...[Buffer.from(path), Buffer.from(bytes)],
  ]);
  const head = [Buffer.from(kind), u64(6), u64(10), u32(4), u32(1), u32(1), Buffer.alloc(32)];
  const body = all(...head, u32(2), Buffer.from("xy"), ...files, ...(adds.length ? [u32(adds.length)] : []), ...added);
  return all(body, createHash("sha256").update(body).digest());
}

test("a record of each kind is read, one cut short is none", async () => {
  const last = [1, 2, 3, 4, 5, 6, 7, 8];
  const plain = await record(written("NGJ2", []));
  assert.deepEqual([plain.seq, plain.len, plain.only, plain.needs, plain.added], [6, 10, null, null, []]);
  assert.deepEqual(plain.blocks, [[8, 68, 2]]);
  assert.equal(Buffer.from(plain.kept["rtc.txt"]).toString(), "ab");
  const adds = await record(written("NGJ3", [["media/upp.nand", 8, last, [9, 9]]]));
  assert.equal(adds.needs, null);
  assert.deepEqual(
    adds.added.map((a) => [a.path, a.at, [...a.after], [...a.bytes]]),
    [["media/upp.nand", 8, last, [9, 9]]],
  );
  const needs = await record(written("NGJ4", [["media/upp.nand", 10, last, []]]));
  assert.deepEqual([needs.needs.at, needs.added], [10, []]);
  assert.equal(fits(new Uint8Array([0, 0, ...last]), needs.needs), true);
  assert.equal(fits(new Uint8Array([0, ...last, 0]), needs.needs), false);
  assert.equal(fits(new Uint8Array(0), needs.needs), false);
  const b = written("NGJ4", [["media/upp.nand", 10, last, []]]);
  assert.deepEqual([await record(b.subarray(0, b.length - 1)), await record(null)], [null, null]);
});

test("the page's script gives the same readers", () => {
  const { file } = disk();
  const c = runInNewContext(READS, { TextDecoder, crypto }).chip(file);
  assert.deepEqual([c.end, c.block(9)[0]], [file.length, 0x99]);
});
