// SPDX-License-Identifier: MPL-2.0
// A new folder's name on a memory card: what no name there can have, and one that is taken. The core makes any other name
// one a card can have (`ngfxe_app_files::card`).

/** What a name on a card can't have in it. */
const NEVER = /["*/:<>?\\|]/;

/** Why a folder can't have `name` where `taken` are the names there; null where it can, or there is none yet. */
export function folderNameWrong(name: string, taken: readonly string[]): string | null {
  const n = name.trim().toLowerCase();
  if (NEVER.test(n)) return "A name can't have any of these in it: \" * / : < > ? \\ |";
  return taken.some((t) => t.toLowerCase() === n) ? "There is a file or folder with this name already." : null;
}
