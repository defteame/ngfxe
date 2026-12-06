// SPDX-License-Identifier: MPL-2.0
// The two lists of *New from flash image*: one row per firmware, whatever the registry offers and whatever is stored
// here (every pair of an offered image's state and its neighbour's), a newer copy never replaced by an older one, and
// every stored image in exactly one place.

import { describe, expect, it } from "vitest";

import type { ImageOfferAction, ImageOfferRow, ImageCard, ImageSource } from "../../core/types";
import { bestOf, byFirmware, firmwareCount, imageLists, type ReadyEntry } from "./readyMade";

/** A row of the offer: build `b`, made by machine behaviour `m` at factory revision `r` (this ngfxe's: 9 and 3). */
function row(m: number, action: ImageOfferAction, r = 3, b = "rh20-0408"): ImageOfferRow {
  const id = `${b}-r${r}-m${m}`;
  return {
    id,
    build: b,
    firmware: "V 04.08 (03-11-03)",
    revision: "rh20-0901 (HWID 0901)",
    board: "rh20-0901",
    hwid: "0901",
    size: 16_777_216,
    download: 6_000_000,
    made: "2026-10-01T00:00:00Z",
    state: "",
    note:
      r !== 3
        ? `made by factory revision ${r}; this ngfxe's is 3 (kept in its own r${r} folder)`
        : m !== 9
          ? `made by machine behaviour ${m}; this ngfxe's is 9: it runs, and this ngfxe's factory would make it anew`
          : null,
    notes: "",
    fits: r === 3 && m === 9,
    action,
    key: action === "power_on" ? `dies/${b}/r${r}/final.nor` : null,
  };
}

/** An image stored here. */
function image(key: string, source: ImageSource, build = "rh20-0408"): ImageCard {
  return {
    key,
    model: "Nokia 6220 (RH-20)",
    product: "RH-20",
    board: "rh20-0901",
    revision: "HWID 0901",
    firmware: "V 04.08",
    source,
    size: 16_777_216,
    sha256: "0".repeat(64),
    build,
    used_by: [],
    whole: true,
    why: null,
  };
}

const DIE = "dies/rh20-0408/r3/final.nor";

/** What a row of the list says of itself, for a table. */
function said(e: ReadyEntry | undefined) {
  return e ? { id: e.id, state: e.state, key: e.key, fetch: e.fetch } : null;
}

/** The offer's order within a firmware: the newest factory revision, then the newest machine behaviour. */
function ordered(rows: ImageOfferRow[]): ImageOfferRow[] {
  const n = (r: ImageOfferRow, what: RegExp) => Number(what.exec(r.id)?.[1] ?? 0);
  return [...rows].sort((a, b) => n(b, /-r(\d+)-/) - n(a, /-r(\d+)-/) || n(b, /-m(\d+)$/) - n(a, /-m(\d+)$/));
}

describe("the registry list's rule", () => {
  it("lists one row a firmware: this ngfxe's own image of it, else the newest", () => {
    const rows = [row(9, "download"), row(8, "download"), row(9, "download", 3, "rh20-0634")];
    expect(byFirmware(rows).map((g) => g.map((r) => r.id))).toEqual([
      ["rh20-0408-r3-m9", "rh20-0408-r3-m8"],
      ["rh20-0634-r3-m9"],
    ]);
    expect(firmwareCount(rows)).toBe(2);
    expect(bestOf([row(10, "download"), row(9, "download"), row(8, "download")])?.id).toBe("rh20-0408-r3-m9");
    expect(bestOf([row(8, "download"), row(7, "download")])?.id).toBe("rh20-0408-r3-m8");
    expect(bestOf([])).toBeUndefined();
    // a firmware on two boards is two firmware
    const other = { ...row(9, "download"), id: "x", board: "rh20-0910" };
    expect(firmwareCount([row(9, "download"), other])).toBe(2);
  });

  // one die a build and factory revision: of two images of one revision's folder, one at most is stored here, and
  // then the other's download would go over it (`replace`)
  const PAIRS: {
    name: string;
    rows: ImageOfferRow[];
    images?: ImageCard[];
    want: { id: string; state: string; key: string | null; fetch: { id: string; replace: boolean } | null };
  }[] = [
    {
      name: "the current and an older one offered, neither here: the current, to download",
      rows: [row(9, "download"), row(8, "download")],
      want: { id: "rh20-0408-r3-m9", state: "download", key: null, fetch: { id: "rh20-0408-r3-m9", replace: false } },
    },
    {
      name: "the current here, an older one offered: the current, on this machine — no Replace by the older",
      rows: [row(9, "power_on"), row(8, "replace")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m9", state: "here", key: DIE, fetch: null },
    },
    {
      name: "an older one here, the current offered: one row, Update",
      rows: [row(9, "replace"), row(8, "power_on")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m9", state: "update", key: DIE, fetch: { id: "rh20-0408-r3-m9", replace: true } },
    },
    {
      name: "only an older one offered, not here: its row, to download",
      rows: [row(8, "download")],
      want: { id: "rh20-0408-r3-m8", state: "download", key: null, fetch: { id: "rh20-0408-r3-m8", replace: false } },
    },
    {
      name: "only an older one offered, and here: its row, on this machine",
      rows: [row(8, "power_on")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m8", state: "here", key: DIE, fetch: null },
    },
    {
      name: "two older ones offered, the older of them here: the newer of the two, Update",
      rows: [row(8, "replace"), row(7, "power_on")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m8", state: "update", key: DIE, fetch: { id: "rh20-0408-r3-m8", replace: true } },
    },
    {
      name: "two older ones offered, the newer of them here: it, on this machine",
      rows: [row(8, "power_on"), row(7, "replace")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m8", state: "here", key: DIE, fetch: null },
    },
    {
      name: "a newer one than this ngfxe's here, this ngfxe's offered: the newer stays — never replaced by an older",
      rows: [row(10, "power_on"), row(9, "replace")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m10", state: "here", key: DIE, fetch: null },
    },
    {
      name: "a newer one than this ngfxe's offered, this ngfxe's here: this ngfxe's, on this machine",
      rows: [row(10, "replace"), row(9, "power_on")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m9", state: "here", key: DIE, fetch: null },
    },
    {
      name: "a newer one than this ngfxe's offered beside it, neither here: this ngfxe's, to download",
      rows: [row(10, "download"), row(9, "download")],
      want: { id: "rh20-0408-r3-m9", state: "download", key: null, fetch: { id: "rh20-0408-r3-m9", replace: false } },
    },
    {
      name: "the current offered, an earlier download here that the service lists no more: Update",
      rows: [row(9, "replace")],
      images: [image(DIE, "ready_made")],
      want: { id: "rh20-0408-r3-m9", state: "update", key: DIE, fetch: { id: "rh20-0408-r3-m9", replace: true } },
    },
    {
      name: "only an older one offered, an unlisted download here: the copy here stays, its own row — nothing replaced",
      rows: [row(8, "replace")],
      images: [image(DIE, "ready_made")],
      want: { id: DIE, state: "kept", key: DIE, fetch: null },
    },
    {
      name: "the current offered where the person's own build sits: Replace, asked — the build is not the row's",
      rows: [row(9, "replace"), row(8, "replace")],
      images: [image(DIE, "built")],
      want: { id: "rh20-0408-r3-m9", state: "replace", key: null, fetch: { id: "rh20-0408-r3-m9", replace: true } },
    },
    {
      name: "the current offered where an image found on this machine sits: Replace, asked",
      rows: [row(9, "replace")],
      images: [image(DIE, "cache")],
      want: { id: "rh20-0408-r3-m9", state: "replace", key: null, fetch: { id: "rh20-0408-r3-m9", replace: true } },
    },
    {
      name: "another factory revision's image here, this ngfxe's offered: Update, into its own folder",
      rows: [row(9, "download"), { ...row(9, "power_on", 2), fits: false }],
      images: [image("dies/rh20-0408/r2/final.nor", "ready_made")],
      want: {
        id: "rh20-0408-r3-m9",
        state: "update",
        key: "dies/rh20-0408/r2/final.nor",
        fetch: { id: "rh20-0408-r3-m9", replace: false },
      },
    },
  ];
  for (const c of PAIRS) {
    it(c.name, () => {
      const lists = imageLists(ordered(c.rows), c.images ?? []);
      expect(lists.ready.filter((e) => e.row !== null || e.state === "kept")).toHaveLength(1);
      expect(said(lists.ready[0])).toEqual(c.want);
      // what is not listed is the rest of the firmware's rows
      const shown = lists.ready[0]?.row ?? null;
      expect(lists.ready[0]?.hidden.map((r) => r.id)).toEqual(
        ordered(c.rows)
          .filter((r) => r !== shown && r.id !== shown?.id)
          .map((r) => r.id),
      );
    });
  }

  it("never fetches over an image on this machine a row that is older than it", () => {
    // every state of two rows of one folder, in either order of age
    const actions: ImageOfferAction[] = ["download", "replace", "power_on"];
    for (const a of actions) {
      for (const b of actions) {
        if (a === "power_on" && b === "power_on") continue;
        for (const [newer, older] of [
          [9, 8],
          [10, 9],
          [8, 7],
        ] as const) {
          const rows = [row(newer, a), row(older, b)];
          const here = rows.find((r) => r.action === "power_on");
          const lists = imageLists(rows, here ? [image(DIE, "ready_made")] : []);
          const e = lists.ready[0];
          expect(lists.ready).toHaveLength(1);
          if (here && e?.fetch) {
            // what is fetched stands before the image here in the offer's order: it is the newer
            expect(rows.findIndex((r) => r.id === e.fetch?.id)).toBeLessThan(rows.indexOf(here));
          }
          if (here) expect(e?.key).toBe(DIE);
        }
      }
    }
  });

  it("puts every image on this machine in one place: a row of the registry's list, or the person's own files", () => {
    const rows = [
      row(9, "power_on"),
      row(8, "replace"),
      row(9, "download", 3, "rh20-0634"),
      row(8, "download", 3, "rh20-0634"),
    ];
    const images = [
      image(DIE, "ready_made"),
      image("images/mine.fls", "file"),
      image("dies/rh20-0501/r3/final.nor", "cache", "rh20-0501"),
      image("dies/rh20-0550/r3/final.nor", "ready_made", "rh20-0550"),
      image("dies/rh20-0620/r3/final.nor", "built", "rh20-0620"),
    ];
    const lists = imageLists(rows, images);
    expect(lists.ready.map((e) => [e.id, e.state])).toEqual([
      ["rh20-0408-r3-m9", "here"],
      ["rh20-0634-r3-m9", "download"],
      // a download the service lists no more is still an image of the registry: never among the person's own files
      ["dies/rh20-0550/r3/final.nor", "kept"],
    ]);
    // the person's own: added from a file, found here — a build is its package's (the other tab's)
    expect(lists.own.map((i) => i.key)).toEqual(["images/mine.fls", "dies/rh20-0501/r3/final.nor"]);
    const placed = [...lists.ready.map((e) => e.key).filter((k) => k !== null), ...lists.own.map((i) => i.key)];
    expect(new Set(placed).size).toBe(placed.length);
    expect(placed).toHaveLength(images.filter((i) => i.source !== "built").length);
  });

  it("keeps a download listed while the image service does not answer", () => {
    const lists = imageLists([], [image(DIE, "ready_made"), image("images/mine.fls", "file")]);
    expect(lists.ready.map((e) => [e.id, e.state, e.row])).toEqual([[DIE, "kept", null]]);
    expect(lists.own.map((i) => i.key)).toEqual(["images/mine.fls"]);
  });

  it("stands an image the service offers for its row whatever its source: found here, or built, byte for byte", () => {
    for (const source of ["cache", "built", "file"] as const) {
      const lists = imageLists([row(9, "power_on")], [image(DIE, source)]);
      expect(said(lists.ready[0])).toEqual({ id: "rh20-0408-r3-m9", state: "here", key: DIE, fetch: null });
      expect(lists.ready[0]?.image?.source).toBe(source);
      expect(lists.own).toEqual([]);
    }
  });

  it("names what a Replace would go over, where the library lists it", () => {
    const mine = image(DIE, "built");
    const lists = imageLists([row(9, "replace")], [mine]);
    expect(lists.ready[0]?.over).toBe(mine);
    expect(imageLists([row(9, "replace")], []).ready[0]?.over).toBeNull();
  });

  it("gives an older factory revision's image its own row once this ngfxe's is here beside it", () => {
    const old = { ...row(9, "power_on", 2), fits: false };
    const lists = imageLists(
      [row(9, "power_on"), old],
      [image(DIE, "ready_made"), image("dies/rh20-0408/r2/final.nor", "ready_made")],
    );
    expect(lists.ready.map((e) => [e.id, e.state, e.row?.id ?? null])).toEqual([
      ["rh20-0408-r3-m9", "here", "rh20-0408-r3-m9"],
      ["dies/rh20-0408/r2/final.nor", "kept", "rh20-0408-r2-m9"],
    ]);
  });
});
