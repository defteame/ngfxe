// SPDX-License-Identifier: MPL-2.0
// A phone's file as a preview takes it. The emulator's app and the firmware studio each have this shape generated from
// their own protocol; the package depends on neither, so it states the shape it reads and each app's type check holds
// its own to it.

/** What a file is, as its bytes say. */
export type FileKind =
  | "jpeg"
  | "gif"
  | "png"
  | "bmp"
  | "wbmp"
  | "nokia-picture"
  | "midi"
  | "nokia-tone"
  | "amr"
  | "amr-wb"
  | "mp3"
  | "aac"
  | "wav"
  | "3gp"
  | "mp4"
  | "jar"
  | "jad"
  | "java-data"
  | "sis"
  | "theme"
  | "zip"
  | "mms"
  | "settings"
  | "vcard"
  | "vcalendar"
  | "html"
  | "wml"
  | "smil"
  | "xml"
  | "text"
  | "unknown";

/** What a file's kind was told by: its bytes, the type the phone's store gives it, or its name's extension. */
export type FileKindBy = "magic" | "store-type" | "extension";

/** A fact about a file, shown as a badge or a line; nothing is refused for one. */
export type FileMark =
  "prebuilt" | "forward-locked" | "being-written" | "cut-short" | "two-copies" | "no-data" | "deleted" | "older-copy";

/** A file. */
export interface FileView {
  id: string;
  /** Its name as it may be shown; none in the studio before its reveal. */
  name?: string;
  kind: FileKind;
  kind_by: FileKindBy;
  /** Its data's length, bytes. */
  size: number;
  /** The time the phone gave it, in the phone's own clock, which has no zone (`2004-12-07T18:03:00`). */
  time?: string;
  store_type?: number;
  /** The kind the phone's store names, where its bytes say another. */
  stored_as?: FileKind;
  marks: readonly FileMark[];
}

/** What a preview shows: the file, and its bytes once the host has them. The kind comes with the file: a preview never
 *  tells it from the bytes. */
export interface PreviewInput {
  file: FileView;
  /** Its bytes; none yet, or none asked for (a kind with no preview needs none). */
  bytes?: Blob | null;
  /** Its whole length, where `bytes` are its first ones only. */
  truncated?: { total: number };
  /** Why the host has no bytes, in words. */
  problem?: string | null;
}

/** A fact beside a preview: its name and its value. */
export interface Fact {
  name: string;
  value: string;
}
