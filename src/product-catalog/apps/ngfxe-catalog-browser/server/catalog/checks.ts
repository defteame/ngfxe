// SPDX-License-Identifier: MPL-2.0
// The checks between files: a product type against its own files, the inventory and the index; its pictures; the
// inventory's product lists against the types' hardware; and the schema versions the files state. Each finding is a
// warning: the file is shown as it is.

import { map, maps, str, strs, text } from "../../src/model/facts.ts";
import { UNKNOWN_FAMILY, VERSION } from "../../src/model/generated/schema.ts";
import type { Inventory, Problem, ProductRow, YamlMap } from "../../src/model/wire.ts";
import { type ProductEntry, pictureOwner } from "./rows.ts";

export type Say = (level: Problem["level"], kind: Problem["kind"], file: string, message: string, at?: string) => void;

/** Checks a product type's files against each other, the inventory and the index. */
export function between(
  row: ProductRow,
  src: { folder: string; entry: YamlMap | null; facts: YamlMap | null; builds: YamlMap | null; inventory: Inventory },
  say: Say,
): void {
  const { folder, entry, facts, builds, inventory } = src;
  const factsFile = `${folder}/facts.yaml`;
  if (facts === null) return;
  const summary = map(facts.summary);
  const designator = text(summary.designator);
  if (builds !== null && text(builds.designator) !== designator) {
    say(
      "warning",
      "between-files",
      `${folder}/builds.yaml`,
      `is for \`${text(builds.designator)}\` and the folder's facts.yaml for \`${designator}\`: make the two designators the same`,
      "designator",
    );
  }
  const generation = folder.split("/")[0] ?? "";
  if (text(summary.generation) !== generation) {
    say(
      "warning",
      "between-files",
      factsFile,
      `says the generation \`${text(summary.generation)}\` in the folder \`${generation}/\`: correct the generation, or move the folder`,
      "summary.generation",
    );
  }
  if (inventory.families.length > 0) {
    const family = text(summary.family);
    if (family !== UNKNOWN_FAMILY && !inventory.families.some((f) => f.id === family && f.generation === generation)) {
      say(
        "warning",
        "between-files",
        factsFile,
        `the family \`${family}\` is not a family of \`${generation}\` in hardware.yaml: add it there, or correct the family`,
        "summary.family",
      );
    }
    for (const node of strs(summary.nodes)) {
      if (!inventory.nodes.some((n) => n.id === node)) {
        say(
          "warning",
          "between-files",
          factsFile,
          `the node \`${node}\` is not a node of hardware.yaml: add it there, or correct the nodes`,
          "summary.nodes",
        );
      }
    }
  }
  // the summary against the index's copy: an edit `cargo xtask catalog gen` has not carried over
  if (entry !== null) {
    const stale = Object.keys(summary).filter((key) => JSON.stringify(summary[key]) !== JSON.stringify(entry[key]));
    const items = maps(facts.hardware).map((h) => text(h.item));
    if (JSON.stringify(items) !== JSON.stringify(strs(entry.hardware))) stale.push("hardware");
    if (stale.length > 0) {
      say(
        "warning",
        "stale-index",
        "index.yaml",
        `\`${row.id}\`: ${stale.map((k) => `\`${k}\``).join(", ")} differ${stale.length === 1 ? "s" : ""} from ${factsFile}, so its conflicts, questions and unknown cells are from before the edit: run \`cargo xtask catalog gen\``,
      );
    }
  }
}

/** Checks a product type's pictures: each recorded display copy in the pictures' folder, and a `same_as` lead naming
 *  a type with a lead picture. */
export function checkPictures(p: ProductEntry, products: ReadonlyMap<string, ProductEntry>, say: Say): void {
  const list = maps(p.facts?.photos);
  for (const [i, e] of list.entries()) {
    const file = str(e.file);
    if (file !== null && !p.pictures.some((x) => x.file === file))
      say(
        "warning",
        "between-files",
        `${p.folder}/facts.yaml`,
        `records the picture \`${file}\`, which is not in the pictures' folder: add the file, or remove its record`,
        `photos[${i}].file`,
      );
  }
  const sameAs = str(list[0]?.same_as);
  if (str(list[0]?.file) === null && sameAs !== null && pictureOwner(p, products) === null)
    say(
      "warning",
      "between-files",
      `${p.folder}/facts.yaml`,
      `shows the pictures of \`${sameAs}\`, which has none: give it a picture, or name another type`,
      "photos[0].same_as",
    );
}

/** Checks the inventory's `products` lists against the types' hardware lists, and each type's items against the
 *  inventory. */
export function checkHardware(
  rows: readonly ProductRow[],
  inventory: Inventory,
  haveInventory: boolean,
  say: Say,
): void {
  const carried = new Map<string, string[]>();
  for (const row of rows) {
    for (const item of strs(row.cells.hardware)) {
      const of = carried.get(item);
      if (of === undefined) carried.set(item, [row.id]);
      else of.push(row.id);
    }
  }
  for (const item of inventory.items) {
    const mine = new Set(carried.get(item.id) ?? []);
    const theirs = new Set(item.products);
    if (mine.size !== theirs.size || [...mine].some((p) => !theirs.has(p))) {
      say(
        "warning",
        "between-files",
        "hardware.yaml",
        `\`${item.id}\`'s \`products\` list does not match the product types' hardware lists (${theirs.size} listed, ${mine.size} carry it): run \`cargo xtask catalog gen\``,
        "items",
      );
    }
  }
  if (!haveInventory) return;
  const known = new Set(inventory.items.map((i) => i.id));
  for (const row of rows) {
    const unknown = strs(row.cells.hardware).filter((i) => !known.has(i));
    if (unknown.length > 0) {
      say(
        "warning",
        "between-files",
        `${row.folder}/facts.yaml`,
        `carries ${unknown.map((i) => `\`${i}\``).join(", ")}, which hardware.yaml does not list: add what is missing there, or correct the hardware list`,
        "hardware",
      );
    }
  }
}

/** Checks the schema versions the files state: one number, and none newer than the browser knows. */
export function checkVersions(versions: ReadonlySet<number>, say: Say): void {
  if (versions.size > 1) {
    say(
      "warning",
      "between-files",
      ".",
      `the files state more than one schema version (${[...versions].sort().join(", ")}): give every file the same version`,
    );
  }
  const newest = Math.max(0, ...versions);
  if (newest > VERSION) {
    say(
      "warning",
      "schema",
      ".",
      `schema ${newest} is newer than this browser's (${VERSION}): fields it does not know are shown as the files hold them; update the browser to read them`,
    );
  }
}
