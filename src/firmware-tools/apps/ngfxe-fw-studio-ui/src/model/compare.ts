// SPDX-License-Identifier: MPL-2.0
// Two images held against each other, in words and in rows of bytes.

import type { Change, PhoneCompare } from "@ngfxe/fw-studio-client";

import { count } from "./format";

/** What became of a thing. */
export function changeWords(c: Change): string {
  return { added: "Added", removed: "Removed", changed: "Changed" }[c];
}

/** "1 added", "2 added, 1 changed": the changes of `list`, or null for none. */
function tally(list: readonly { change: Change }[], one: string): string | null {
  const parts = (["added", "removed", "changed"] as const).flatMap((c) => {
    const n = list.filter((x) => x.change === c).length;
    return n === 0 ? [] : [{ n, c }];
  });
  const [first, ...rest] = parts;
  if (first === undefined) return null;
  return [`${count(first.n, one)} ${first.c}`, ...rest.map((p) => `${p.n} ${p.c}`)].join(", ");
}

/** How much differs, in a line: "1 file added · 5 records added, 5 changed · 39 rewritten unchanged · 4 of 256 blocks", and
 *  of phones with a NAND "· 3 of 1024 NAND blocks". The records a phone writes again at each start are counted with the
 *  rest: they did change. */
export function changesWords(c: PhoneCompare): string {
  const nand = c.nand ?? null;
  if (c.blocks.length === 0 && (nand === null || nand.blocks.length === 0))
    return "The images are the same, byte for byte.";
  return [
    tally(c.files, "file"),
    tally(c.records, "record"),
    c.moved === 0 ? null : `${c.moved} rewritten unchanged`,
    c.pages_afresh === 0 ? null : `${count(c.pages_afresh, "page")} started afresh`,
    `${c.blocks.length} of ${count(c.of_blocks, "block")}`,
    nand === null ? null : `${nand.blocks.length} of ${count(nand.of_blocks, "NAND block")}`,
  ]
    .filter((x) => x !== null)
    .join(" · ");
}

/** A row of bytes in both: its offset, and each byte's value on either side (null past its end). */
export interface DiffRow {
  at: number;
  cells: { a: number | null; b: number | null }[];
}

/** The rows of `cols` bytes in which `a` and `b` differ, each with the row before and after it; of a thing only one side
 *  has (null), its every row. */
export function differing(a: Uint8Array | null, b: Uint8Array | null, cols: number): DiffRow[] {
  const len = Math.max(a?.length ?? 0, b?.length ?? 0);
  const rows = Math.ceil(len / cols);
  const at = (x: Uint8Array | null, i: number) => x?.[i] ?? null;
  const differs = (r: number) => {
    for (let i = r * cols; i < Math.min((r + 1) * cols, len); i++) if (at(a, i) !== at(b, i)) return true;
    return false;
  };
  const marked = Array.from({ length: rows }, (_, r) => a === null || b === null || differs(r));
  return marked.flatMap((_, r): DiffRow[] => {
    if (marked[r] !== true && marked[r - 1] !== true && marked[r + 1] !== true) return [];
    const cells = Array.from({ length: cols }, (_, i) => ({ a: at(a, r * cols + i), b: at(b, r * cols + i) }));
    return [{ at: r * cols, cells }];
  });
}
