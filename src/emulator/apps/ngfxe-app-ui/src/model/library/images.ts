// SPDX-License-Identifier: MPL-2.0
// A model's flash images as its page lists them: one list, each image in exactly one row. Pre-built first (the
// registry's, here or not: `./readyMade.ts` decides each row and its state), then built here from firmware files, then
// imported; newest first within each. Pure: the offer's rows and the kept images in, the rows out.

import { nandOf } from "@ngfxe/core";
import type { ImageOfferRow, ImageCard } from "../../core/types";
import { imageLists, type ReadyEntry } from "./readyMade";

/** Where an image came from, as its row's badge says. */
export type ImageKind = "premade" | "built" | "imported";

export interface ImageEntry {
  /** The row's identity (the drivers' `data-image`): the offer row's id, else the image's key. */
  id: string;
  kind: ImageKind;
  /** A pre-built image's row in the registry's list (its state, what it fetches); null for the others. */
  ready: ReadyEntry | null;
  /** The kept image the row starts phones from (its key), if any. */
  key: string | null;
  image: ImageCard | null;
  /** The version (`V 06.34`) and its date (`31-01-05`, empty where unknown). */
  version: string;
  date: string;
}

/** What a flash image of a model of two flash memories holds, as its row and the new phone's line say it: its NOR and
 *  its NAND where the NAND came with it (kept beside it, `media`), else its NOR alone; nothing for a model of one. The
 *  models of two are those of a family with a NAND (`@ngfxe/core`'s `nandOf`: the 6230's NOR, and its NAND with the
 *  Gallery). */
export function memoriesOf(i: Pick<ImageCard, "product" | "media">): string | null {
  if (i.media != null) return "NOR and NAND";
  return nandOf(i.product) !== null ? "NOR only" : null;
}

/** A kept image's size as its row says it: `size`, and the medium kept beside it with it. */
export function withMedia(size: number, i: Pick<ImageCard, "media"> | null | undefined): number {
  return size + (i?.media ?? 0);
}

/** The images as an import finds them before it begins: each key with the medium kept beside it (`media`), none. */
export type ImagesBefore = ReadonlyMap<string, number | null>;

/** The images listed before an import began ([`ImagesBefore`]). */
export function imagesBefore(images: readonly Pick<ImageCard, "key" | "media">[]): ImagesBefore {
  return new Map(images.map((i) => [i.key, i.media ?? null]));
}

/** The images an import brought or changed, by key, in the library's order: each it listed new, and each that took a
 *  medium beside it (a NAND joining the 6230's NOR already here). Each is marked alike on its model's page. */
export function changedBy(before: ImagesBefore, images: readonly Pick<ImageCard, "key" | "media">[]): string[] {
  return images.filter((i) => !before.has(i.key) || before.get(i.key) !== (i.media ?? null)).map((i) => i.key);
}

/** A firmware's version (`V 06.34`) and the date after it (`(31-01-05)` → `31-01-05`). */
export function versionOf(firmware: string): { version: string; date: string } {
  const m = /^(V\s*\S+)\s*(?:\(([^)]*)\))?/.exec(firmware.trim());
  return m ? { version: m[1] ?? firmware, date: m[2] ?? "" } : { version: firmware, date: "" };
}

/** A version's numbers (`V 06.34` → [6, 34]; letters sort as nothing). */
function numbers(version: string): number[] {
  return (version.match(/\d+/g) ?? []).map(Number);
}

/** Newest first: by version, then date (`yy-mm-dd`, or as written). */
function newestFirst(a: ImageEntry, b: ImageEntry): number {
  const [x, y] = [numbers(a.version), numbers(b.version)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (y[i] ?? -1) - (x[i] ?? -1);
    if (d !== 0) return d;
  }
  return b.date.localeCompare(a.date);
}

/** A kept image's kind: from the registry, pre-built; built from firmware files here, built; else imported. */
export function kindOf(i: ImageCard): ImageKind {
  return i.source === "ready_made" ? "premade" : i.source === "built" ? "built" : "imported";
}

/** The list: `rows`, the model's offer rows in order; `images`, its kept images of every source; `firmware`, an image's
 *  firmware as the pages spell it. */
export function imageEntries(
  rows: readonly ImageOfferRow[],
  images: readonly ImageCard[],
  firmware: (row: ImageOfferRow | null, image: ImageCard | null) => string = (r, i) => r?.firmware ?? i?.firmware ?? "",
): ImageEntry[] {
  const { ready, own } = imageLists(rows, images);
  const entry = (id: string, kind: ImageKind, r: ReadyEntry | null, image: ImageCard | null): ImageEntry => ({
    id,
    kind,
    ready: r,
    key: r ? r.key : (image?.key ?? null),
    image,
    ...versionOf(firmware(r?.row ?? null, image)),
  });
  const premade = ready.map((r) => entry(r.id, "premade", r, r.image));
  const stood = new Set(ready.map((r) => r.key).filter((k) => k !== null));
  const built = images
    .filter((i) => i.source === "built" && !stood.has(i.key))
    .map((i) => entry(i.key, "built", null, i));
  const imported = own.map((i) => entry(i.key, "imported", null, i));
  return [...premade.sort(newestFirst), ...built.sort(newestFirst), ...imported.sort(newestFirst)];
}
