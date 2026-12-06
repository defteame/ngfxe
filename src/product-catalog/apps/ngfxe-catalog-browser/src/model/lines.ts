// SPDX-License-Identifier: MPL-2.0
// A list's groups and rows as the lines a table or a gallery draws, one after another: a group's heading, then its
// rows, `perLine` to a line (one in a table, as many cards as fit in a gallery). A folded group's rows are left out. In
// a table, a folded model's row can unfold: its other product types follow it as lines of their own.

import type { Group } from "./list.ts";
import type { Row } from "./wire.ts";

export type Line =
  | { kind: "group"; group: Group; depth: number; open: boolean }
  | {
      kind: "rows";
      rows: Row[];
      depth: number;
      /** A folded model's row: how many product types it stands for, and whether they are shown. */
      model?: { types: number; open: boolean };
      /** One of an unfolded model's other product types. */
      member?: boolean;
    };

export interface LineOptions {
  /** How many rows a line holds. */
  perLine?: number | undefined;
  /** The models shown unfolded, by their row's id. */
  unfolded?: ReadonlySet<string> | undefined;
  /** A folded model's other product types; none where rows do not unfold. */
  members?: ((row: Row) => readonly Row[]) | undefined;
}

/** The lines of `rows` grouped as `groups` (null: not grouped), with the groups in `folded` (by path) closed. */
export function linesOf(
  rows: readonly Row[],
  groups: readonly Group[] | null,
  folded: ReadonlySet<string>,
  opts: LineOptions = {},
): Line[] {
  const perLine = Math.max(1, opts.perLine ?? 1);
  const out: Line[] = [];
  const add = (list: readonly Row[], depth: number) => {
    if (perLine > 1 || opts.members === undefined) {
      for (let i = 0; i < list.length; i += perLine)
        out.push({ kind: "rows", rows: list.slice(i, i + perLine), depth });
      return;
    }
    for (const row of list) {
      const others = opts.members(row);
      if (others.length === 0) {
        out.push({ kind: "rows", rows: [row], depth });
        continue;
      }
      const open = opts.unfolded?.has(row.id) === true;
      out.push({ kind: "rows", rows: [row], depth, model: { types: others.length + 1, open } });
      if (open) for (const m of others) out.push({ kind: "rows", rows: [m], depth: depth + 1, member: true });
    }
  };
  if (groups === null) {
    add(rows, 0);
    return out;
  }
  const walk = (list: readonly Group[], depth: number) => {
    for (const group of list) {
      const open = !folded.has(group.path);
      out.push({ kind: "group", group, depth, open });
      if (!open) continue;
      if (group.kids !== null) walk(group.kids, depth + 1);
      else add(group.rows, depth + 1);
    }
  };
  walk(groups, 0);
  return out;
}

/** The rows the lines show, in order. */
export const rowsOfLines = (lines: readonly Line[]): Row[] => lines.flatMap((l) => (l.kind === "rows" ? l.rows : []));
