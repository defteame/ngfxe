// SPDX-License-Identifier: MPL-2.0
// A model's pre-built flash images as its page lists them. Pure: the registry's rows of the model and the images kept
// here in; the two lists of *New from flash image* out (the registry's list, one row per firmware; the person's own
// image files), so every image kept here stands in exactly one place. A download is never listed among the person's
// own.
//
// One row per firmware: the registry may offer several images of one firmware and board (made again by a later machine
// behaviour or factory revision, newest first). The row shown is the one this ngfxe's factory would make (`fits`), else
// the newest. What is kept here decides its state:
// - nothing: download;
// - the row's own image: here (Start, and its removal);
// - an older registry image, the row newer: update, the newer fetched over the older (which still starts phones);
// - a newer image than the row's (this ngfxe being the older): here, that image's row; a newer copy is never replaced
//   by an older one;
// - another image where the download would go: one from the registry (its `origin`) is updated where the row is this
//   ngfxe's own, else stays a row of its own (kept); the person's own is theirs, and the row offers to replace it,
//   asked first.
//
// An image from the registry that no row stands for (withdrawn, or the registry not answering) is a kept row too.

import type { ImageOfferRow, ImageCard } from "../../core/types";

/** Where a row of the registry's list stands. */
type ReadyState = "download" | "here" | "update" | "replace" | "kept";

export interface ReadyEntry {
  /** The row's identity (the list's key, the drivers' `data-image`): the offer row's id, or for an image no row stands
   *  for, its key. */
  id: string;
  state: ReadyState;
  /** The offer row shown (firmware, revision, sizes, notes, and why it does not fit), where there is one. */
  row: ImageOfferRow | null;
  /** The kept image the row starts phones from and removes (its key), if any. */
  key: string | null;
  image: ImageCard | null;
  /** What the row fetches (Download, Update, Replace…): the offer row's id, and whether it replaces an image. */
  fetch: { id: string; replace: boolean } | null;
  /** `replace`: the person's own image it would replace, where the library lists it. */
  over: ImageCard | null;
  /** The offer's other rows of this firmware, not listed. */
  hidden: readonly ImageOfferRow[];
}

/** The two lists of *New from flash image*. */
interface ImageLists {
  /** The registry's list: the offer's firmware in order, then the images only kept here. */
  ready: ReadyEntry[];
  /** The person's own image files: imported, or found here. */
  own: ImageCard[];
}

function sameFirmware(a: ImageOfferRow, b: ImageOfferRow): boolean {
  return a.build === b.build && a.board === b.board;
}

/** The offer's rows by firmware (build and board), in the offer's order: newest first within a firmware
 *  (`offer::offer`: factory revision, then machine behaviour). */
export function byFirmware(rows: readonly ImageOfferRow[]): ImageOfferRow[][] {
  const groups: ImageOfferRow[][] = [];
  for (const r of rows) {
    const g = groups.find((x) => x[0] !== undefined && sameFirmware(x[0], r));
    if (g) g.push(r);
    else groups.push([r]);
  }
  return groups;
}

/** How many firmware the rows are (a firmware offered twice counts once). */
export function firmwareCount(rows: readonly ImageOfferRow[]): number {
  return byFirmware(rows).length;
}

/** The row to list from a firmware's group: this ngfxe's own, else the newest. */
export function bestOf(group: readonly ImageOfferRow[]): ImageOfferRow | undefined {
  return group.find((r) => r.fits) ?? group[0];
}

/** The lists: `rows`, the model's offer rows in order; `images`, the model's kept images from every source. */
export function imageLists(rows: readonly ImageOfferRow[], images: readonly ImageCard[]): ImageLists {
  const card = (key: string | null) => (key === null ? null : (images.find((i) => i.key === key) ?? null));
  const rowKeys = new Set(rows.map((r) => r.key).filter((k) => k !== null));
  const ready: ReadyEntry[] = [];
  /** The images a row stands for (its Start and removal are the row's). */
  const stood = new Set<string>();
  const stand = (e: ReadyEntry) => {
    if (e.key !== null) stood.add(e.key);
    ready.push(e);
  };
  for (const group of byFirmware(rows)) {
    const best = bestOf(group);
    if (!best) continue;
    const others = (shown: ImageOfferRow) => group.filter((r) => r !== shown);
    // the newest registry image of this firmware kept here
    const held = group.find((r) => r.action === "power_on" && r.key !== null);
    if (held) {
      if (held === best || group.indexOf(held) < group.indexOf(best)) {
        // the row's own image, or one newer than this ngfxe's own: never replaced by an older one
        stand({
          id: held.id,
          state: "here",
          row: held,
          key: held.key,
          image: card(held.key),
          fetch: null,
          over: null,
          hidden: others(held),
        });
      } else {
        stand({
          id: best.id,
          state: "update",
          row: best,
          key: held.key,
          image: card(held.key),
          fetch: { id: best.id, replace: best.action === "replace" },
          over: null,
          hidden: others(best),
        });
      }
      continue;
    }
    if (best.action !== "replace") {
      stand({
        id: best.id,
        state: "download",
        row: best,
        key: null,
        image: null,
        fetch: { id: best.id, replace: false },
        over: null,
        hidden: others(best),
      });
      continue;
    }
    // another image of this build where the download would go, none of the registry's rows
    const other = images.find((i) => i.build === best.build && !rowKeys.has(i.key) && !stood.has(i.key)) ?? null;
    if (other?.source === "ready_made") {
      if (best.fits) {
        // it came from the registry, which now offers this ngfxe's own in its place
        stand({
          id: best.id,
          state: "update",
          row: best,
          key: other.key,
          image: other,
          fetch: { id: best.id, replace: true },
          over: null,
          hidden: others(best),
        });
      } else {
        // the registry's offer is not this ngfxe's own and may be older: the copy here stays, a row of its own
        stand({
          id: other.key,
          state: "kept",
          row: null,
          key: other.key,
          image: other,
          fetch: null,
          over: null,
          hidden: group,
        });
      }
      continue;
    }
    stand({
      id: best.id,
      state: "replace",
      row: best,
      key: null,
      image: null,
      fetch: { id: best.id, replace: true },
      over: other,
      hidden: others(best),
    });
  }
  const own: ImageCard[] = [];
  for (const i of images) {
    if (stood.has(i.key)) continue;
    if (i.source === "ready_made") {
      // from the registry, no row stands for it: its own row
      stand({
        id: i.key,
        state: "kept",
        row: rows.find((r) => r.key === i.key) ?? null,
        key: i.key,
        image: i,
        fetch: null,
        over: null,
        hidden: [],
      });
    } else if (i.source !== "built") {
      own.push(i);
    }
  }
  return { ready, own };
}
