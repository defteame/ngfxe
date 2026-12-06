// SPDX-License-Identifier: MPL-2.0
// The hardware revisions a new phone may be made as: those the emulator runs that its firmware runs on.

import type { ImageCard, RevisionSupport, Support } from "../../core/types";

const NO_REVISIONS: RevisionSupport[] = [];

/** The revisions a new phone may be made as: those the emulator runs that its firmware runs on (the table's build, else
 *  the board its image was made on). */
export function revisionsFor(
  img: ImageCard | undefined,
  all: readonly RevisionSupport[],
  support: Support | null,
): RevisionSupport[] {
  if (!img || all.length <= 1) return NO_REVISIONS;
  const build = support?.models.flatMap((m) => m.builds).find((b) => b.build === img.build);
  const boards = build ? build.boards : [img.board];
  return all.filter((r) => r.runs && boards.includes(r.board));
}

/** A revision's words where its row's label says "HWID": its number alone (`HWID 0901` → `0901`). */
export function revisionWords(r: Pick<RevisionSupport, "name">): string {
  return r.name.replace(/^HWID\s+/, "");
}
