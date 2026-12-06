// SPDX-License-Identifier: MPL-2.0
// Variants folded under their model: the lists show one row per model with its product types inside (the 5320
// XpressMusic is one row), unless a person asks to see every product type apart.
//
// **One model**: the types sold under one model name in one generation (`summary.model`), plus any type that shows
// another type's account, specification or pictures (`same_as`), folded under the type it names even when its name
// differs (the 3100b shows the 3100's pictures). A model named `unknown` folds nothing.
// **Lead** (the type the row shows and links to): the type the others' `same_as` names most, else one with its own
// pictures, else the first by designator.
//
// The server marks each type's model (`fold`, the lead's designator, and `types`); the page folds the rows that pass
// the filters ([[foldRows]]).

import { naturalFolded } from "./sort.ts";
import type { Row } from "./wire.ts";

/** The fields of a product type that folding reads. */
export interface FoldInput {
  id: string;
  generation: string | null;
  model: string | null;
  /** The product type whose account, specification or pictures it shows (`same_as`), or null. */
  sameAs: string | null;
  /** Whether it has its own pictures. */
  ownPictures: boolean;
}

/** A model: the lead's designator and all its types, the lead first, the rest by designator. */
export interface ModelOf {
  lead: string;
  types: string[];
}

/** The model of each product type, by id. */
export function modelsOf(types: readonly FoldInput[]): Map<string, ModelOf> {
  const byId = new Map(types.map((t) => [t.id, t]));
  // follow `same_as` to its end; the catalog's chains are a step or two, so four steps is a safe cap
  const root = (t: FoldInput): FoldInput => {
    let at = t;
    for (let i = 0; i < 4 && at.sameAs !== null; i++) {
      const next = byId.get(at.sameAs);
      if (next === undefined || next === at) break;
      at = next;
    }
    return at;
  };
  const keyOf = (t: FoldInput): string => {
    const r = root(t);
    return r.model !== null && r.model !== "" && r.model !== "unknown"
      ? `${r.generation ?? ""}/${r.model}`
      : `#${r.id}`;
  };
  const groups = new Map<string, FoldInput[]>();
  const named = new Map<string, number>();
  for (const t of types) {
    const key = keyOf(t);
    const g = groups.get(key);
    if (g === undefined) groups.set(key, [t]);
    else g.push(t);
    if (t.sameAs !== null && t.sameAs !== t.id) named.set(t.sameAs, (named.get(t.sameAs) ?? 0) + 1);
  }
  const out = new Map<string, ModelOf>();
  for (const members of groups.values()) {
    const ranked = [...members].sort(
      (a, b) =>
        (named.get(b.id) ?? 0) - (named.get(a.id) ?? 0) ||
        Number(b.ownPictures) - Number(a.ownPictures) ||
        naturalFolded(a.id, b.id),
    );
    const lead = ranked[0]?.id ?? "";
    const rest = members
      .filter((m) => m.id !== lead)
      .map((m) => m.id)
      .sort(naturalFolded);
    const model: ModelOf = { lead, types: [lead, ...rest] };
    for (const m of members) out.set(m.id, model);
  }
  return out;
}

/** A row's model: its lead's designator; an inventory item's own id. */
export const foldKey = (row: Row): string => ("fold" in row ? row.fold : row.id);

/** A row as the lists show it: folded, it lists the product types shown that it stands for, its own first. */
export type FoldedRow = Row & { members?: readonly string[] };

/** The shown product types a folded row stands for; just the row's id when it is not folded. */
export function membersOf(row: FoldedRow): readonly string[] {
  return row.members !== undefined && row.members.length > 0 ? row.members : [row.id];
}

/** The rows folded by model, one row per model at its first type's position: the lead's row if it is among them,
 *  else the first type's, listing the types shown in `members`. */
export function foldRows(rows: readonly Row[]): FoldedRow[] {
  const groups = new Map<string, Row[]>();
  for (const row of rows) {
    const key = foldKey(row);
    const g = groups.get(key);
    if (g === undefined) groups.set(key, [row]);
    else g.push(row);
  }
  const out: FoldedRow[] = [];
  for (const [key, members] of groups) {
    const shown = members.find((r) => r.id === key) ?? members[0];
    if (shown === undefined) continue;
    out.push({ ...shown, members: [shown.id, ...members.filter((r) => r !== shown).map((r) => r.id)] });
  }
  return out;
}

/** A model's designators in short form: `RM-409`, `416`, `417`. A designator with the first one's prefix is written
 *  by its number alone. */
export function typesParts(ids: readonly string[]): string[] {
  const [first, ...rest] = ids;
  if (first === undefined) return [];
  const prefix = /^[A-Z]+-/.exec(first)?.[0] ?? null;
  return [first, ...rest.map((id) => (prefix !== null && id.startsWith(prefix) ? id.slice(prefix.length) : id))];
}

/** A model's designators in short form, as the timeline's cards show them: `RM-409 · 416 · 417`. */
export function typesWords(ids: readonly string[]): string {
  return typesParts(ids).join(" · ");
}
