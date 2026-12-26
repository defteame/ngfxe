// SPDX-License-Identifier: MPL-2.0
// Special texts in the page's words: what each is called, and what a person gives for it.

import { LOGO_DOTS, noService, PICTURE_DOTS, PICTURE_TEXT_MAX, type SmartKind } from "@ngfxe/core";

export { PICTURE_TEXT_MAX, type SmartKind };

/** What each is called. */
export const SPECIAL: Record<SmartKind, string> = {
  card: "Business card",
  entry: "Calendar entry",
  tone: "Ringtone",
  logo: "Operator logo",
  "group-logo": "Group logo",
  picture: "Picture message",
  bookmark: "Bookmark",
};

/** The most bytes of a file that is sent as text: more than any special text holds (the core tells). */
export const SPECIAL_FILE_MAX = 16 * 1024;

/** A kind sent as a file's text: what the file is, and what the picker offers. */
export const SPECIAL_FILE: Partial<Record<SmartKind, { is: string; accept: string }>> = {
  card: { is: "A vCard, .vcf", accept: ".vcf,text/vcard,text/x-vcard" },
  entry: { is: "A vCalendar entry, .vcs", accept: ".vcs,text/x-vcalendar" },
  tone: { is: "A melody written in RTTTL, .rtttl or .txt", accept: ".rtttl,.rtx,.txt" },
};

/** A kind sent as a picture: its dots, across and down. */
export const SPECIAL_DOTS: Partial<Record<SmartKind, readonly [number, number]>> = {
  logo: LOGO_DOTS,
  "group-logo": LOGO_DOTS,
  picture: PICTURE_DOTS,
};

/** A bookmark as it goes: the page's address and its name. Null while either is not one. */
export function bookmarkOf(url: string, name: string): string | null {
  return noService(url, "") === "address" || name.trim() === "" ? null : `${url} ${name.trim()}`;
}

/** Why a text can't go under a picture (`ngfxe_net_vocab::smart`): its letters are not ISO 8859-1's, or it is too
 *  long; null where it can. */
export function noPictureText(text: string): "letters" | "long" | null {
  const letters = Array.from(text.trim(), (c) => c.codePointAt(0) ?? 0);
  if (letters.some((c) => c > 0xff || c < 0x20 || (c >= 0x7f && c < 0xa0))) return "letters";
  return letters.length > PICTURE_TEXT_MAX ? "long" : null;
}
