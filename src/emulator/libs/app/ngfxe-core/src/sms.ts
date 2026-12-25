// SPDX-License-Identifier: MPL-2.0
// How many short messages a text to the phone takes, who it may come from, and what a service message and a cell
// broadcast hold. The twin of the network's rules (`ngfxe_net_vocab::sms`, `push` and `broadcast`, which say them), its
// tables and numbers the Rust's own (`./generated/protocol.ts`), held to them by the cases the Rust writes
// (`./generated/sms-cases.json`, `cargo xtask gen ts`).

import {
  BROADCAST_PAGES_MAX,
  BROADCAST_ROOM,
  BROADCAST_TOPIC_MAX,
  SERVICE_MAX,
  SMS_GSM7,
  SMS_GSM7_MORE,
  SMS_NAME_MAX,
  SMS_NUMBER_MAX,
  SMS_ROOM,
} from "./generated/protocol.ts";

/** `c` as it is sent: a control character goes as `?`, but for a new line and a new page. */
function sent(c: string): string {
  const n = c.codePointAt(0) ?? 0;
  const control = n < 0x20 || (n >= 0x7f && n < 0xa0);
  return control && c !== "\n" && c !== "\r" && c !== "\f" ? "?" : c;
}

/** The places `c` takes in the network's alphabet, or null where it has no such character. */
function places(c: string): 1 | 2 | null {
  if (SMS_GSM7.includes(c)) return 1;
  return SMS_GSM7_MORE.includes(c) ? 2 : null;
}

/** The places each character of `text` takes, in the network's alphabet where it has them all (`gsm7`), else in UCS-2. */
function takesOf(text: string): { alphabet: "gsm7" | "ucs2"; takes: number[] } {
  const chars = Array.from(text, sent);
  const plain = chars.map(places);
  const seven = !plain.includes(null);
  return { alphabet: seven ? "gsm7" : "ucs2", takes: chars.map((c, i) => (seven ? (plain[i] ?? 1) : c.length)) };
}

/** The parts of `room` places that characters of `takes` fill, one after the other, no character cut in two. */
function filled(takes: readonly number[], room: number): number {
  let parts = 1;
  let used = 0;
  for (const t of takes) {
    if (used + t > room) {
      parts += 1;
      used = 0;
    }
    used += t;
  }
  return parts;
}

/** How many messages `text` goes in: one where it fits, else parts filled one after the other, no character cut in two. */
export function smsCount(text: string): number {
  const { alphabet, takes } = takesOf(text);
  const [alone, part] = SMS_ROOM[alphabet];
  return takes.reduce((n, t) => n + t, 0) <= alone ? 1 : filled(takes, part);
}

/** Whether a name can hold `c`: a character of the network's alphabet's first table, a place of its own, and no control
 *  character. */
function inName(c: string): boolean {
  const n = c.codePointAt(0) ?? 0;
  const control = n < 0x20 || (n >= 0x7f && n < 0xa0);
  return !control && c !== "\u001b" && SMS_GSM7.includes(c);
}

/** Why `from` is no sender: `blank` (nothing, or spaces alone), the first character a name can't hold, or `long` (a
 *  name of more than `SMS_NAME_MAX` characters); null where it is one (`smsSender`). */
export function smsNoSender(from: string): { blank: true } | { char: string } | { long: true } | null {
  if (from.replaceAll(" ", "") === "") return { blank: true };
  const digits = from.startsWith("+") ? from.slice(1) : from;
  if (digits.length > 0 && digits.length <= SMS_NUMBER_MAX && /^[0-9]+$/.test(digits)) return null;
  const chars = Array.from(from);
  const bad = chars.find((c) => !inName(c));
  if (bad !== undefined) return { char: bad };
  return chars.length > SMS_NAME_MAX ? { long: true } : null;
}

/** What `from` is as a text's sender: a number of up to `SMS_NUMBER_MAX` digits, `+` first when international, a name
 *  of up to `SMS_NAME_MAX` characters of the network's alphabet's first table (letters, digits, spaces and its signs),
 *  not spaces alone, or null for neither (`smsNoSender` says why). */
export function smsSender(from: string): "number" | "name" | null {
  const digits = from.startsWith("+") ? from.slice(1) : from;
  if (digits.length > 0 && digits.length <= SMS_NUMBER_MAX && /^[0-9]+$/.test(digits)) return "number";
  return smsNoSender(from) === null ? "name" : null;
}

/** Why the network doesn't take a service message with the page `url` and `text`: `address` (it starts with neither
 *  `http://` nor `https://`, names no host, or holds a space or a character outside ASCII), or `long` (the two take more
 *  than `SERVICE_MAX` bytes); null where it does. */
export function noService(url: string, text: string): "address" | "long" | null {
  if (!/^https?:\/\/[A-Za-z0-9][!-~]*$/.test(url)) return "address";
  return new TextEncoder().encode(url + text).length > SERVICE_MAX ? "long" : null;
}

/** Why the network doesn't broadcast `text` on `topic`: `topic` (not a whole number from 0 to `BROADCAST_TOPIC_MAX`),
 *  `blank` (no text, or spaces alone), or `long` (more than `BROADCAST_PAGES_MAX` pages); null where it does. */
export function noBroadcast(topic: number, text: string): "topic" | "blank" | "long" | null {
  if (!Number.isInteger(topic) || topic < 0 || topic > BROADCAST_TOPIC_MAX) return "topic";
  if (text.trim() === "") return "blank";
  const { alphabet, takes } = takesOf(text);
  return filled(takes, BROADCAST_ROOM[alphabet]) > BROADCAST_PAGES_MAX ? "long" : null;
}
