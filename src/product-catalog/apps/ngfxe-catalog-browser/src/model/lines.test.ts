// SPDX-License-Identifier: MPL-2.0
// The lines a table and a gallery draw: the same groups and rows in the same order, whatever a line holds.
import { describe, expect, it } from "vitest";

import { FIXTURE, catalogOf } from "../../test/support.ts";
import { linesOf, rowsOfLines } from "./lines.ts";
import { deriveListing } from "./listing.ts";
import { emptyState } from "./list.ts";
import { lookupsOf } from "./lookups.ts";

const lookups = lookupsOf((await catalogOf(FIXTURE)).current.index);
const listed = (group: string[]) =>
  deriveListing(
    lookups.products,
    { ...emptyState(), group },
    { list: "products", catalogue: lookups.productCatalogue, rich: true, cells: new Map(), deep: {}, hits: null },
  );
const heads = (lines: ReturnType<typeof linesOf>) => lines.flatMap((l) => (l.kind === "group" ? [l.group.path] : []));

describe("a list's lines", () => {
  it("flattens groups and folds to the same rows for a table and a gallery", () => {
    const { shown, groups } = listed(["family", "generation"]);
    const table = linesOf(shown, groups, new Set());
    const gallery = linesOf(shown, groups, new Set(), { perLine: 3 });
    expect(rowsOfLines(gallery).map((r) => r.id)).toEqual(rowsOfLines(table).map((r) => r.id));
    expect(heads(gallery)).toEqual(heads(table));
    expect(heads(table)).toEqual([
      "/mad",
      "/mad/dct3",
      "/upp",
      "/upp/dct4",
      "/tiku",
      "/tiku/dct4",
      "/rap",
      "/rap/bb5",
      "/unknown",
      "/unknown/dct4",
    ]);
    // a line holds at most its share
    expect(gallery.every((l) => l.kind === "group" || l.rows.length <= 3)).toBe(true);
    // a folded group keeps its heading and leaves its rows out, in both
    const folded = new Set(["/upp"]);
    for (const perLine of [1, 3]) {
      const lines = linesOf(shown, groups, folded, { perLine });
      expect(heads(lines)).not.toContain("/upp/dct4");
      expect(rowsOfLines(lines).map((r) => r.id)).not.toContain("ZA-1");
    }
  });

  it("unfolds a model's row into its other product types, a table's alone", () => {
    const { shown, members } = listed([]);
    const closed = linesOf(shown, null, new Set(), { members });
    const model = closed.find((l) => l.kind === "rows" && l.model !== undefined);
    expect(model?.kind === "rows" ? [model.rows[0]?.id, model.model] : null).toEqual([
      "ZA-1",
      { types: 2, open: false },
    ]);
    const open = linesOf(shown, null, new Set(), { members, unfolded: new Set(["ZA-1"]) });
    const ids = rowsOfLines(open).map((r) => r.id);
    expect(ids.slice(ids.indexOf("ZA-1"), ids.indexOf("ZA-1") + 2)).toEqual(["ZA-1", "ZA-2"]);
    expect(open.find((l) => l.kind === "rows" && l.rows[0]?.id === "ZA-2")).toMatchObject({ member: true, depth: 1 });
    // a gallery's cards stand for their model whole
    expect(rowsOfLines(linesOf(shown, null, new Set(), { members, perLine: 4 })).map((r) => r.id)).toEqual(
      rowsOfLines(closed).map((r) => r.id),
    );
  });
});
