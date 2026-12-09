// SPDX-License-Identifier: MPL-2.0
// A list of files as a person asked for it: searched by words of its names, and in the order they chose. What is shown is what
// *Select all*, *Save all* and a preview's arrows go by.

import { kindWords } from "@ngfxe/preview";

import { searchedIn, type Listed } from "./apps";
import type { FolderRow, Listing, Place } from "./listing";

/** What a list is sorted by; `default` is the list's own order. */
export const SORTS = ["default", "name", "date", "size", "kind"] as const;
export type SortBy = (typeof SORTS)[number];

/** An order: `back`, turned round. */
export interface Sort {
  by: SortBy;
  back: boolean;
}

export const DEFAULT_SORT: Sort = { by: "default", back: false };

/** Each order's name, and how it goes: as it is first chosen, and turned round. The default is one order alone. */
export const SORT_WORDS: Record<SortBy, { name: string; ways?: readonly [string, string] }> = {
  default: { name: "Default" },
  name: { name: "Name", ways: ["A to Z", "Z to A"] },
  date: { name: "Date", ways: ["Newest first", "Oldest first"] },
  size: { name: "Size", ways: ["Largest first", "Smallest first"] },
  kind: { name: "Kind", ways: ["A to Z", "Z to A"] },
};

/** The orders a place offers: by kind where files of every kind stand together. */
export function sortsAt(place: Place): readonly SortBy[] {
  return place.at === "folder" ? SORTS : SORTS.filter((s) => s !== "kind");
}

/** The order `now` after `by` was chosen: chosen again, it turns round. */
export function sortedBy(now: Sort, by: SortBy): Sort {
  return { by, back: by !== "default" && now.by === by && !now.back };
}

/** As people count: `Image2` before `Image10`, whatever the case and the accents. */
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
const byName = (a: { name?: string }, b: { name?: string }) => names.compare(a.name ?? "", b.name ?? "");

/** `files` in the order `sort`, alike ones by name; without a date, the last whichever way it goes. */
function ordered(files: readonly Listed[], sort: Sort): Listed[] {
  const turn = sort.back ? -1 : 1;
  const by: Record<Exclude<SortBy, "default">, (a: Listed, b: Listed) => number> = {
    name: (a, b) => turn * byName(a, b),
    date: (a, b) => {
      if (a.time === undefined || b.time === undefined)
        return Number(a.time === undefined) - Number(b.time === undefined);
      return turn * b.time.localeCompare(a.time);
    },
    size: (a, b) => turn * (b.size - a.size),
    kind: (a, b) => turn * names.compare(kindWords(a.kind), kindWords(b.kind)),
  };
  return sort.by === "default" ? [...files] : [...files].sort((a, b) => by[sort.by as "name"](a, b) || byName(a, b));
}

/** The folders over them: by name and by size, as the files; a folder has no date and no kind. */
function orderedFolders(folders: readonly FolderRow[], sort: Sort): FolderRow[] {
  const turn = sort.back ? -1 : 1;
  if (sort.by === "name") return [...folders].sort((a, b) => turn * byName(a, b));
  if (sort.by === "size") return [...folders].sort((a, b) => turn * (b.bytes - a.bytes) || byName(a, b));
  return [...folders];
}

/** A text as it is searched: no case, no accents. */
const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Whether `name` has every word of `words` somewhere in it, in any order. */
export function nameMatches(name: string, words: string): boolean {
  const n = plain(name);
  return plain(words)
    .split(/\s+/)
    .every((w) => n.includes(w));
}

export const searches = (words: string): boolean => words.trim() !== "";

/** `l` as it is shown: searched for `words`, which looks through everything below the place, and in the order `sort`. */
export function shownOf(l: Listing, place: Place, words: string, sort: Sort): Listing {
  const order = sortsAt(place).includes(sort.by) ? sort : DEFAULT_SORT;
  if (searches(words)) {
    const of = place.at === "group" ? l.files : l.within;
    const found = ordered(
      of.filter((f) => nameMatches(searchedIn(f), words)),
      order,
    );
    return { folders: [], files: found, within: found };
  }
  const files = ordered(l.files, order);
  return { folders: orderedFolders(l.folders, order), files, within: place.at === "group" ? files : l.within };
}
