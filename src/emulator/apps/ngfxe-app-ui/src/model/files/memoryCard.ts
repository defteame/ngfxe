// SPDX-License-Identifier: MPL-2.0
// A phone's memory card in the page: the sizes a new one has, what a file is called on it, and whether putting one in, or taking
// it out, would delete a card (the core's own rule, `ngfxe_app_model::folder::card_steps`, which refuses it unasked).

import { formatSize } from "@ngfxe/ui-kit/format";

import type { CardFrom, CardSlot, NewMemoryCard, PhoneFile, Space } from "../../core/types";
import { DRIVES } from "./drives";

/** The folder the memory card's files are listed in, beside the phone memory's (`ngfxe_app_files::places::CARD`). */
export const CARD_FOLDER = "Memory card";

/** Whether a file lies on the memory card, as a kind's list names the card or as the drives do. */
export function onCard(f: Pick<PhoneFile, "folder">): boolean {
  return f.folder[0] === CARD_FOLDER || f.folder[0] === DRIVES.card;
}

/** What a memory card's files and folders take, in words: tenths of a megabyte, never rounded up (a card reads full only
 *  when it is: `127.6 MB`), kilobytes below a tenth of one (`14.3 KB`, `0 KB`), bytes below a tenth of a kilobyte. */
export function cardUse(bytes: number): string {
  const n = Math.max(0, Math.floor(bytes));
  if (n >= 100_000) return `${(Math.floor(n / 100_000) / 10).toFixed(1)} MB`;
  if (n === 0) return "0 KB";
  return n < 100 ? `${String(n)} B` : `${(Math.floor(n / 100) / 10).toFixed(1)} KB`;
}

/** What files take, in words, as the card's room is said beside them: in tenths of a megabyte from 100 MB too
 *  (`128.7 MB`, where the kit's sizes leave the tenth off), the kit's own sizes below that and from a gigabyte. */
export function filesSize(bytes: number): string {
  const tenths = Math.round(bytes / 100_000);
  return tenths >= 1000 && tenths < 10_000 ? `${(tenths / 10).toFixed(1)} MB` : formatSize(bytes);
}

/** How full the memory card is: `3.1 MB of 32 MB used`, what its files and folders take (`cardUse`) of the size the card
 *  is sold as (`cardSize`, from the room its volume has). */
export function cardUsed(s: Space): string {
  return `${cardUse(s.used)} of ${cardSize(s.size)} used`;
}

/** How much room the phone's memory has left, counted as the phone counts it: 1,024 bytes a kilobyte, where the page's other
 *  sizes count in thousands. Tenths of a megabyte, below one of a kilobyte (`6.1 MB free`, `54.0 kB free`), to the nearest. */
export function memoryFree(s: Space): string {
  const n = Math.max(0, s.size - s.used) / 1024;
  return n < 1024 ? `${n.toFixed(1)} kB free` : `${(n / 1024).toFixed(1)} MB free`;
}

/** The sizes a new card is offered in, megabytes; the phone came with the first. */
export const CARD_MB: readonly number[] = [32, 64, 128];

/** A card's size in words, as cards are sold. */
export function cardSize(bytes: number | undefined): string {
  if (bytes === undefined) return "";
  const mb = [8, 16, 32, 64, 128, 256, 512, 1024].find((n) => bytes <= n * 1_048_576) ?? Math.round(bytes / 1_000_000);
  return `${String(mb)} MB`;
}

/** What a new phone's card is made of, by the configuration's choice. */
export type NewCardChoice = "none" | `empty-${number}` | "files" | "image";

/** The card a new phone with a slot starts with where nothing else is chosen: an empty one of the smallest size, as the
 *  6230's box had it. */
export const NEW_CARD_DEFAULT: NewCardChoice = `empty-${CARD_MB[0] ?? 32}`;

/** The card the choice makes, with the files given where it takes some (a browser's); null for none. A card with files
 *  asks no size: the core makes it the smallest offered that holds them. */
export function newCardOf(choice: NewCardChoice, files: readonly File[] = []): NewMemoryCard | null {
  if (choice === "none") return null;
  if (choice === "files" || choice === "image") return { from: choice, files: cardFiles(choice, files) };
  return { from: "empty", mb: Number(choice.slice("empty-".length)) };
}

/** Whether a card put in from `from` (null: the card only taken out) deletes the one taken out before. */
export function losesCard(from: CardFrom | null, slot: CardSlot): boolean {
  return from !== "out" && slot.card !== undefined && slot.out !== undefined;
}

/** The files as they go on the card: each by its name, a folder's without the folder's own name. */
export function cardFiles(from: CardFrom, files: readonly File[]): { path: string; file: File }[] {
  return files.map((file) => {
    const inside = from === "folder" ? file.webkitRelativePath.split("/").slice(1).join("/") : "";
    return { path: inside === "" ? file.name : inside, file };
  });
}
