// SPDX-License-Identifier: MPL-2.0
// Test helpers: the test catalog (`./fixture.ts`) in a temporary folder, its pictures beside it, copies a test may
// edit, and drawn pictures to add to a copy (the fixture itself has none).
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { Catalog } from "../server/catalog/catalog.ts";
import { type FieldValue, type ProductRow, type Row, cellOf, isProduct } from "../src/model/wire.ts";
import { picturesOf, writeFixture } from "./fixture.ts";
import { webp } from "./webp.ts";

export { picturesOf };
export type { Catalog };

const made: string[] = [];

/** The test catalog, written once per process and removed at exit. Read-only: edit a [[copyOfFixture]]. */
export const FIXTURE = join(mkdtempSync(join(tmpdir(), "ngfxe-catalog-fixture-")), "catalog");
writeFixture(FIXTURE);
process.on("exit", () => {
  rmSync(join(FIXTURE, ".."), { recursive: true, force: true });
});

/** A temporary folder, removed by [[cleanup]]. */
export function tempDir(prefix = "ngfxe-catalog-test-"): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  made.push(dir);
  return dir;
}

/** A copy of the test catalog, and of its pictures, that a test may edit. */
export function copyOfFixture(): string {
  const dir = join(tempDir(), "catalog");
  cpSync(FIXTURE, dir, { recursive: true });
  cpSync(picturesOf(FIXTURE), picturesOf(dir), { recursive: true });
  return dir;
}

/** A test catalog, read, its pictures beside it. */
export async function catalogOf(dir: string, originals: string | null = null): Promise<Catalog> {
  const catalog = new Catalog(dir, picturesOf(dir), originals);
  await catalog.refresh();
  return catalog;
}

/** A row's fields by id, its members among them, as the field list reads them (`cellOf`). */
export function fieldsOf(row: Row | undefined): Record<string, FieldValue> {
  if (row === undefined) return {};
  const members = isProduct(row)
    ? ["id", "designator", "model", "generation", "family", "folder", "year", "date", "types", "variant_of"]
    : ["id", "name", "kind"];
  return Object.fromEntries([...members, ...Object.keys(row.cells)].map((k) => [k, cellOf(row, k) ?? null]));
}

/** A product type's row made up for a test: no picture, its own model, the given members and cells. */
export function madeRow(id: string, more: Partial<Omit<ProductRow, "id">> = {}): ProductRow {
  return {
    id,
    model: id,
    generation: null,
    family: null,
    folder: `dct4/${id.toLowerCase()}`,
    year: null,
    date: null,
    picture: null,
    fold: id,
    types: [id],
    variantOf: null,
    sameAs: null,
    cells: {},
    ...more,
  };
}

/** A temporary test catalog with the worked examples (`./examples.ts`), their pictures drawn. */
export function examplesFixture(): string {
  const dir = join(tempDir(), "catalog");
  writeFixture(dir, { examples: true });
  return dir;
}

/** Removes the temporary folders made so far (for `afterAll`). */
export function cleanup(): void {
  for (const dir of made.splice(0)) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}

/** Replaces the first `from` with `to` in a file of a catalog copy; throws when `from` is missing. */
export function edit(root: string, rel: string, from: string, to: string): void {
  const path = join(root, rel);
  const text = readFileSync(path, "utf8");
  if (!text.includes(from)) throw new Error(`${rel} has no \`${from}\``);
  writeFileSync(path, text.replace(from, to));
}

/** A lossless WebP of `width` × `height` pixels: a phone-shaped block of one colour on white. */
export function picture(
  width: number,
  height: number,
  [r, g, b]: [number, number, number] = [40, 70, 160],
): Uint8Array {
  const data = new Uint8Array(width * height * 4).fill(255);
  for (let y = Math.floor(height * 0.05); y < height * 0.95; y++) {
    for (let x = Math.floor(width * 0.2); x < width * 0.8; x++) {
      const i = (y * width + x) * 4;
      data[i] = r;
      data[i + 1] = g;
      data[i + 2] = b;
    }
  }
  return webp(data, width, height);
}

/** A `photos` entry for a drawn display copy in the pictures' folder; its original is held outside the repository. */
function pictureRecord(file: string, width: number, height: number, view: string, first: boolean): string {
  return [
    `  ${first ? "- " : "  "}file: "${file}"`,
    '    original_format: "tif"',
    `    view: "${view}"`,
    '    kind: "Nokia press photo"',
    '    confidence: "high"',
    '    file_sha256: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"',
    `    file_bytes: 1000`,
    `    file_width: ${width}`,
    `    file_height: ${height}`,
    '    note: "a drawn test picture"',
    "",
  ].join("\n");
}

/** Replaces a product type's `photos` list in a catalog copy's `facts.yaml`. */
function setPhotos(root: string, folder: string, list: string): void {
  const path = join(root, folder, "facts.yaml");
  const text = readFileSync(path, "utf8");
  const at = text.indexOf("\nphotos:");
  const end = text.indexOf("\n\nidentity:\n");
  if (at < 0 || end < at) throw new Error(`${folder}/facts.yaml has no photos list before identity`);
  writeFileSync(path, `${text.slice(0, at)}\nphotos:\n${list.replace(/\n$/, "")}${text.slice(end)}`);
}

/** Adds a drawn lead picture (`<folder>/lead.webp` in the pictures' folder) and its record to a product type in a
 *  catalog copy. */
export function addPhoto(root: string, folder: string, width = 300, height = 600): void {
  mkdirSync(join(picturesOf(root), folder), { recursive: true });
  writeFileSync(join(picturesOf(root), folder, "lead.webp"), picture(width, height));
  setPhotos(root, folder, pictureRecord(`${folder}/lead.webp`, width, height, "front", true));
}

/** Adds two drawn pictures, the lead (front) and the back, to a product type in a catalog copy. */
export function addPhotos(root: string, folder: string): void {
  addPhoto(root, folder);
  writeFileSync(join(picturesOf(root), folder, "back.webp"), picture(300, 600, [160, 70, 40]));
  setPhotos(
    root,
    folder,
    `${pictureRecord(`${folder}/lead.webp`, 300, 600, "front", true)}${pictureRecord(`${folder}/back.webp`, 300, 600, "back", true)}`,
  );
}

/** Makes a product type in a catalog copy show another's pictures (`same_as`). */
export function sharePhoto(root: string, folder: string, of: string): void {
  setPhotos(root, folder, `  - same_as: "${of}"\n`);
}

/** The bytes of a held original, as a test's originals folder stores it. */
export const HELD_ORIGINAL = new TextEncoder().encode("an original held outside the repository, written for the tests");

/** A `photos` entry whose original is held outside the repository, with [[HELD_ORIGINAL]]'s digest and size. */
function heldRecord(file: string, view: string): string {
  return [
    `  - file: "${file}"`,
    '    original_format: "tif"',
    `    view: "${view}"`,
    '    kind: "Nokia press photo"',
    '    confidence: "high"',
    `    sha256: "${createHash("sha256").update(HELD_ORIGINAL).digest("hex")}"`,
    `    bytes: ${HELD_ORIGINAL.length}`,
    "    width: 2000",
    "    height: 4000",
    '    file_sha256: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"',
    "    file_bytes: 1000",
    "    file_width: 300",
    "    file_height: 600",
    "",
  ].join("\n");
}

/** Adds a drawn lead and three drawn pictures whose originals are held outside the repository. In the originals
 *  folder `originals` (as `<generation>/<folder>/<view>-original.tif`), `back`'s matches its record, `left`'s is
 *  missing, and `right`'s has the recorded size but other bytes. */
export function addHeldOriginals(root: string, folder: string, originals: string): void {
  addPhoto(root, folder);
  for (const view of ["back", "left", "right"])
    writeFileSync(join(picturesOf(root), folder, `${view}.webp`), picture(300, 600));
  setPhotos(
    root,
    folder,
    `${pictureRecord(`${folder}/lead.webp`, 300, 600, "front", true)}${["back", "left", "right"]
      .map((v) => heldRecord(`${folder}/${v}.webp`, v))
      .join("")}`,
  );
  mkdirSync(join(originals, folder), { recursive: true });
  writeFileSync(join(originals, folder, "back-original.tif"), HELD_ORIGINAL);
  writeFileSync(join(originals, folder, "right-original.tif"), HELD_ORIGINAL.slice().reverse());
}
