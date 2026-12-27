// SPDX-License-Identifier: MPL-2.0
// The card beside the phone, sorted: the one file that is on its way now, and the others by where they stand. A file
// moves from one group to another as it goes, and within a group the order never changes, so nothing jumps under the
// person's eyes. What a row of the list says of its file is here too: its state where the group's heading doesn't say it,
// then what it is and how large. The words of the file at work are `./says.ts`'s.

import type { FileKind } from "@ngfxe/preview";
import { formatSize } from "@ngfxe/ui-kit/format";

import type { ItemView, QueueCmd } from "../../core/types";
import { brief, kindOf, percent, says, type Says } from "./says";

/** The headings of the groups. */
export const NOT_SENT = "Not sent";
export const WAITING = "Waiting";
export const DONE = "Done";

/** The files given to the phone, by where they stand. */
export interface Sorted {
  /** The one that is being sent or waits for its person, over the list; the only file always. */
  now: ItemView | null;
  /** Those that did not go, and those taken back. */
  notSent: ItemView[];
  /** Those still to go, in the order they were added. */
  waiting: ItemView[];
  /** Those on the phone, the newest first. */
  done: ItemView[];
}

const isNotSent = ({ stage: { stage } }: ItemView) => stage === "refused" || stage === "cancelled";
const isDone = ({ stage: { stage } }: ItemView) => stage === "installed" || stage === "sent";

/** The file over the list: the first on its way that needs its person, else the one being sent, else any at work, else
 *  the next; with none on its way, the last that its person still does something with on the phone. */
function nowOf(items: readonly ItemView[]): ItemView | null {
  if (items.length === 1) return items[0] ?? null;
  const going = items.filter((i) => !isNotSent(i) && !isDone(i));
  return (
    going.find((i) => says(i).tone === "step") ??
    going.find((i) => percent(i) !== null) ??
    going.find((i) => i.stage.stage !== "checked") ??
    going[0] ??
    items.findLast((i) => says(i).tone === "step") ??
    null
  );
}

export function sorted(items: readonly ItemView[]): Sorted {
  const now = nowOf(items);
  const rest = items.filter((i) => i !== now);
  return {
    now,
    notSent: rest.filter(isNotSent),
    waiting: rest.filter((i) => !isNotSent(i) && !isDone(i)),
    done: rest.filter(isDone).toReversed(),
  };
}

/** What takes an item back. One that only waited leaves the list at once, as nothing of it had begun; if it has begun
 *  meanwhile, the first does nothing and it is cancelled as any other. */
export const cancelCmds = (i: ItemView): QueueCmd[] => [
  ...(i.stage.stage === "checked" ? [{ op: "remove", item: i.id } as const] : []),
  { op: "cancel", item: i.id },
];

/** Whether sending an item that did not go again can help: not one the phone doesn't take, unless another way is left to
 *  choose. */
export const againHelps = ({ stage: s, routes }: ItemView): boolean =>
  s.stage === "cancelled" || (s.stage === "refused" && (s.why !== "not_taken" || routes.length > 1));

/** What a row says of its file's state. */
export interface RowSays {
  tone: Says["tone"];
  /** Before its facts, where the heading over the row doesn't say it. */
  lead?: string;
  /** The lead says where the file is on the phone. */
  placed?: boolean;
  /** Why it did not go. */
  why?: string;
  /** What helps, or what is left to do on the phone. */
  more?: string;
}

export function rowSays(i: ItemView): RowSays {
  const { tone, line, step, note } = says(i);
  const more = (words: string | undefined) => (words === undefined ? {} : { more: words });
  const s = i.stage;
  switch (s.stage) {
    case "refused":
      return { tone, why: `${line}.`, ...more(note) };
    case "cancelled":
      return { tone, lead: "Cancelled", ...more(s.words === "" ? undefined : s.words) };
    case "installed":
      return { tone, lead: line, placed: line.includes(" ") };
    case "sent":
      if (tone === "warn") return { tone, lead: "Sent", ...more(`The phone doesn't list it yet. ${note ?? ""}`) };
      return { tone: "good", lead: "Sent", ...more(step === undefined ? note : `On the phone: ${step}`) };
    default: {
      const lead = brief(i);
      return { tone, ...(lead === null ? {} : { lead }) };
    }
  }
}

/** The items of one group whose hint (`more`) stands right over them already: of rows in a row with the same one only the
 *  first says it. `over`: the file over the list, whose own words are read just before the group's first row. A file that
 *  failed always says its own. */
export function hintsAbove(items: readonly ItemView[], over: ItemView | null): ReadonlySet<number> {
  const hints = [over, ...items].map((i) => (i !== null && isDone(i) ? rowSays(i).more : undefined));
  return new Set(items.filter((_, k) => hints[k + 1] !== undefined && hints[k + 1] === hints[k]).map((i) => i.id));
}

/** A file's facts: what it is and its size (a card written into Contacts sends no file). `way`, where its row says the
 *  one it takes, stands for what it is, which its symbol shows. */
export function itemFacts(i: ItemView, way: string | null = null): string[] {
  const size = i.bytes === 0 ? [] : [formatSize(i.bytes)];
  return way === null ? [kindOf(i.kind), ...size] : [...(size.length > 0 ? size : [kindOf(i.kind)]), way];
}

/** The files' own names, where the item is called otherwise (a program by its own name). */
export const ownNames = (i: ItemView): string | null =>
  i.files.length === 1 && i.files[0] === i.title ? null : i.files.join(", ");

/** The kinds by their names' extensions, as the core's `KINDS` has them. */
const BY_EXT: Readonly<Record<string, FileKind>> = {
  jar: "jar",
  jad: "jad",
  sis: "sis",
  jpg: "jpeg",
  jpeg: "jpeg",
  gif: "gif",
  png: "png",
  bmp: "bmp",
  wbmp: "wbmp",
  mid: "midi",
  midi: "midi",
  nrt: "nokia-tone",
  ott: "nokia-tone",
  amr: "amr",
  vcf: "vcard",
  vcs: "vcalendar",
  mp3: "mp3",
  aac: "aac",
  m4a: "aac",
  "3gp": "3gp",
  mp4: "mp4",
  wav: "wav",
  nth: "theme",
};

/** The kind whose symbol stands for an item: its files' by their names, an app's before its descriptor's. */
export function symbolOf(i: ItemView): FileKind {
  const kinds = i.files.map((f) => BY_EXT[f.slice(f.lastIndexOf(".") + 1).toLowerCase()] ?? "unknown");
  return kinds.find((k) => k !== "jad" && k !== "unknown") ?? kinds[0] ?? "unknown";
}

const files = (n: number) => (n === 1 ? "1 file" : `${String(n)} files`);

/** Said to a screen reader as files are added. */
export const addedWords = (n: number) => `${files(n)} added`;

/** Said to a screen reader as items that waited leave the list. */
export const cancelledWords = (n: number) => `${files(n)} cancelled`;

/** Said to a screen reader as items end: each with how, or how many were taken back at once. */
export function endedWords(items: readonly ItemView[]): string {
  if (items.length > 1 && items.every((i) => i.stage.stage === "cancelled")) return cancelledWords(items.length);
  return items
    .map((i) => {
      const { lead, why, more } = rowSays(i);
      return `${i.title}: ${[lead === undefined ? undefined : `${lead}.`, why, more].filter(Boolean).join(" ")}`;
    })
    .join(" ");
}
