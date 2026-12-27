// SPDX-License-Identifier: MPL-2.0
// The drives of a phone taken whole, by *All files › Save all* and by *Export all content…*: how much that is, counted from the
// listing before a drive's own list is read, and what an export calls them.

import type { FilesView } from "../../core/types";
import { type DriveLists, driveRows, letterIn, listedId } from "./drives";
import { isPrebuilt, tally, type Tally } from "./listing";

/** What the drives hold as the listing stands. Without `prebuilt` as *All files* leaves out what came with the phone: the ROM,
 *  and those of the listing's files that are not in it, which its list tells (a ROM's is ever the same); null until that is
 *  read. */
export function drivesTally(view: FilesView, lists: DriveLists, prebuilt: boolean): Tally | null {
  const all = driveRows(view, prebuilt).reduce(
    (n, d) => ({ files: n.files + d.files, bytes: n.bytes + d.bytes }),
    tally([]),
  );
  const came = prebuilt ? [] : view.files.filter(isPrebuilt);
  if (came.length === 0) return all;
  if (lists.built_in === undefined && view.drives?.some((d) => d.drive === "built_in") === true) return null;
  const rom = new Set(lists.built_in?.list.folders.flatMap((f) => f.files.map((x) => listedId(x.id))));
  const out = tally(came.filter((f) => !rom.has(f.id)));
  return { files: all.files - out.files, bytes: all.bytes - out.bytes };
}

/** What *Export all content…* calls the drives it takes: `File system (C:, E: and Z:)`. */
export function fileSystemName(view: FilesView, prebuilt: boolean): string {
  const taken = driveRows(view, prebuilt);
  const letters = (taken.length > 0 ? taken : driveRows(view, true)).flatMap((d) => letterIn(d.name) ?? []);
  const last = letters.pop() ?? "";
  return `File system (${letters.length === 0 ? last : `${letters.join(", ")} and ${last}`})`;
}
