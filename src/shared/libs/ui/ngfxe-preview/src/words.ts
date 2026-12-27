// SPDX-License-Identifier: MPL-2.0
// A file in words: its kind, its marks, its facts and the line a list shows of it. Written once here, so the app's rows,
// the previews and the studio's details say the same of the same file.

import type { Fact, FileKind, FileMark, FileView } from "./types";

/** What a kind is to a person: something to look at, to listen to, to watch, to read, to run, or none of them. */
export type Medium = "picture" | "sound" | "video" | "text" | "app" | "other";

const KINDS: Record<FileKind, { words: string; medium: Medium }> = {
  jpeg: { words: "JPEG picture", medium: "picture" },
  gif: { words: "GIF picture", medium: "picture" },
  png: { words: "PNG picture", medium: "picture" },
  bmp: { words: "BMP picture", medium: "picture" },
  wbmp: { words: "WBMP picture", medium: "picture" },
  "nokia-picture": { words: "Nokia picture", medium: "picture" },
  midi: { words: "MIDI tone", medium: "sound" },
  "nokia-tone": { words: "Nokia ringing tone", medium: "sound" },
  amr: { words: "AMR recording", medium: "sound" },
  "amr-wb": { words: "AMR wideband recording", medium: "sound" },
  mp3: { words: "MP3 sound", medium: "sound" },
  aac: { words: "AAC sound", medium: "sound" },
  wav: { words: "WAV sound", medium: "sound" },
  "3gp": { words: "3GP video", medium: "video" },
  mp4: { words: "MP4 video", medium: "video" },
  jar: { words: "Java app", medium: "app" },
  jad: { words: "Java app description", medium: "text" },
  "java-data": { words: "Java app data", medium: "app" },
  sis: { words: "Symbian app", medium: "app" },
  theme: { words: "Theme", medium: "other" },
  zip: { words: "ZIP archive", medium: "other" },
  mms: { words: "Multimedia message", medium: "other" },
  settings: { words: "Operator settings", medium: "other" },
  vcard: { words: "Business card", medium: "text" },
  vcalendar: { words: "Calendar entry", medium: "text" },
  html: { words: "Web page", medium: "text" },
  wml: { words: "WAP page", medium: "text" },
  smil: { words: "Message layout", medium: "text" },
  xml: { words: "XML document", medium: "text" },
  text: { words: "Text", medium: "text" },
  unknown: { words: "File of an unknown kind", medium: "other" },
};

/** A kind in words: *JPEG picture*, *MIDI tone*. */
export function kindWords(kind: FileKind): string {
  return KINDS[kind].words;
}

/** What a kind is to a person. */
export function mediumOf(kind: FileKind): Medium {
  return KINDS[kind].medium;
}

/** A mark as a badge. The forward lock is a fact line of the details, never a badge. */
export const MARK_WORDS: Record<Exclude<FileMark, "forward-locked">, string> = {
  prebuilt: "Pre-built",
  "being-written": "Being written",
  "cut-short": "May be cut short",
  "two-copies": "Two copies",
  "no-data": "No bytes",
  deleted: "Deleted on the phone",
  "older-copy": "Older copy",
};

/** A mark's line in the details, where it needs one. */
const MARK_LINES: Partial<Record<FileMark, string>> = {
  "being-written": "The phone is writing it. It can be saved once it stops changing.",
  "cut-short": "The phone stopped while writing it.",
  "two-copies": "The phone was moving it: one of its records is there twice.",
  "no-data": "Its bytes are not in the flash.",
  deleted: "Its bytes stay in flash until the page is cleaned.",
  "older-copy": "The phone wrote it again since: this is what is left of an earlier write.",
};

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"] as const;

/** The phone's time in words: *7 Dec 2004 18:03*. It is the phone's own clock, with no zone, so it is read as written
 *  and never moved to this computer's; null where it is no time. */
export function phoneTime(time: string | undefined): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(time ?? "");
  if (m === null) return null;
  const month = MONTHS[Number(m[2]) - 1];
  return month === undefined ? null : `${Number(m[3])} ${month} ${m[1] ?? ""} ${m[4] ?? ""}:${m[5] ?? ""}`;
}

/** The kinds whose words start with a vowel's sound. */
const VOWEL: ReadonlySet<FileKind> = new Set<FileKind>(["amr", "amr-wb", "aac", "mp3", "mp4", "xml", "settings"]);

/** A kind with its article: *a MIDI tone*, *an AMR recording*. */
function aKind(kind: FileKind): string {
  return `${VOWEL.has(kind) ? "an" : "a"} ${kindWords(kind)}`;
}

/** The sentence for a file whose bytes are not what the phone's store says: *Stored as a MIDI tone; it is an AMR
 *  recording.* Null where they agree. */
export function storedAsWords(file: Pick<FileView, "kind" | "stored_as">): string | null {
  if (file.stored_as === undefined || file.stored_as === file.kind || file.kind === "unknown") return null;
  return `Stored as ${aKind(file.stored_as)}; it is ${aKind(file.kind)}.`;
}

/** A file's line in a list, what is wanted first in front, as a narrow list shows only what has room: its size and its
 *  kind, its time, then the host's own (the folder it lies in). */
export function rowFacts(file: FileView, size: (bytes: number) => string, more: readonly string[] = []): string[] {
  const time = phoneTime(file.time);
  return [size(file.size), kindWords(file.kind), ...(time === null ? [] : [time]), ...more];
}

/** What a preview found in a picture, for its facts. */
export interface PictureFacts {
  width: number;
  height: number;
  frames: number;
}

/** A file's facts beside its preview: its kind (an animation's frames with it), what the picture measures, its size and
 *  time, the host's own, then what is out of the ordinary. */
export function factsOf(
  file: FileView,
  size: (bytes: number) => string,
  more: readonly Fact[] = [],
  picture: PictureFacts | null = null,
): Fact[] {
  const time = phoneTime(file.time);
  const stored = storedAsWords(file);
  const kind = kindWords(file.kind);
  return [
    { name: "Kind", value: picture !== null && picture.frames > 1 ? `${kind}, ${picture.frames} frames` : kind },
    ...(picture === null ? [] : [{ name: "Dimensions", value: `${picture.width} × ${picture.height} pixels` }]),
    { name: "Size", value: size(file.size) },
    ...(time === null ? [] : [{ name: "Date", value: time }]),
    ...more,
    ...(stored === null ? [] : [{ name: "Type", value: stored }]),
    ...(file.marks.includes("forward-locked") ? [{ name: "Attributes", value: "Forward-locked on the phone" }] : []),
    ...file.marks.flatMap((m) => {
      const line = MARK_LINES[m];
      return line === undefined ? [] : [{ name: "State", value: line }];
    }),
  ];
}
