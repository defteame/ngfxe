// SPDX-License-Identifier: MPL-2.0
// The built-in sounds' credits: each work of another's (the music) with its author's credit verbatim, its page, licence
// and the files made of it; the project's own sounds get one closing line. From the sounds' manifest
// (`@ngfxe/core/sound-credits.json`, `cargo xtask gen ts`), so the words are the same offline, in the desktop app and
// on the site. Read by Credits and licences alone, in a chunk of its own.

import credits from "@ngfxe/core/sound-credits.json" with { type: "json" };

interface SoundPiece {
  title: string;
  author: string;
  page: string;
  licence: { spdx: string; url: string; words: string; read: string };
  credit: string[];
  uses: { file: string; use: string; changes: string }[];
}

/** The credited pieces in the manifest's order: others' works alone. */
export const SOUND_PIECES: readonly SoundPiece[] = (credits as { pieces: SoundPiece[] }).pieces;

/** The closing line: every other built-in sound is the project's own. */
export const OTHER_SOUNDS: string = (credits as { others: string }).others;

/** A piece's credit as text: the lines its author asks for, else its title, author and licence. */
export function creditText(p: SoundPiece): string {
  return p.credit.length > 0 ? p.credit.join("\n") : `"${p.title}" ${p.author}\n${p.licence.words}`;
}

/** A short credit for where a piece is named: `"Sneaky Snitch", Kevin MacLeod, CC BY 4.0`. */
export function shortCredit(title: string): string {
  const p = SOUND_PIECES.find((x) => x.title === title);
  if (!p) return `"${title}"`;
  const licence = p.licence.spdx.startsWith("CC-BY-")
    ? `CC BY ${p.licence.spdx.slice("CC-BY-".length)}`
    : p.licence.spdx === "CC0-1.0"
      ? "CC0"
      : "public domain";
  return `"${p.title}", ${p.author}, ${licence}`;
}
