// SPDX-License-Identifier: MPL-2.0
// A phone's personal data as the page shows it: who a number is, texts sent in parts put together, the conversations with
// the multimedia messages among them, the calendar and the calls in order. Two spellings of a number are compared as the
// exported files compare them (`ngfxe_media::personal`), so a conversation here is the same one there.

import type {
  Calendar,
  Call,
  Contact,
  MultimediaMessage,
  MultimediaPart,
  FileKindShown,
  Personal,
  PersonalData,
  PersonalList,
  PhoneFile,
  TextMessage,
} from "../../core/types";

/** A number as two spellings of it compare: its digits, without what an international one starts with. */
function digits(number: string): string {
  const d = number.replace(/\D/g, "");
  return d.replace(/^0+/, "") || d;
}

/** Whether two numbers (as `digits` has them) are one person's: the same, or, from seven digits on, the one written
 *  without its country or area. */
function sameNumber(a: string, b: string): boolean {
  return a === b || (Math.min(a.length, b.length) >= 7 && (a.endsWith(b) || b.endsWith(a)));
}

/** The contacts' names by number: a number written whole before one that only ends like it; empty where none has it. */
export function namesOf(contacts: readonly Contact[]): (number: string) => string {
  const known = contacts.flatMap((c) =>
    c.name === "" ? [] : c.numbers.map((n) => ({ d: digits(n.number), name: c.name })).filter((k) => k.d !== ""),
  );
  return (number) => {
    const d = digits(number);
    if (d === "") return "";
    return (known.find((k) => k.d === d) ?? known.find((k) => sameNumber(k.d, d)))?.name ?? "";
  };
}

/** A text of the phone's, the parts of a longer one put together. */
export interface Text {
  id: string;
  m: TextMessage;
  /** What it was read as: itself, or its parts. */
  of: readonly TextMessage[];
}

const idOf = (m: TextMessage) => `${m.keeper} ${m.folder} ${m.location}`;

/** `messages` with the parts of each longer text put together, in the first one's place; a part the phone does not hold is
 *  marked. */
export function joined(messages: readonly TextMessage[]): Text[] {
  const long = (m: TextMessage) =>
    !m.data && m.part !== null && m.part.of > 1 && m.part.number >= 1 && m.part.number <= m.part.of ? m.part : null;
  const groups = new Map<string, TextMessage[]>();
  const keyed = messages.map((m) => {
    const p = long(m);
    if (p === null) return { m, key: null };
    const key = JSON.stringify([m.keeper, m.folder, m.kind, m.number, p.reference, p.of]);
    const all = groups.get(key);
    if (all === undefined) groups.set(key, [m]);
    else if (!all.some((x) => x.part?.number === p.number)) all.push(m);
    return { m, key };
  });
  const out: Text[] = [];
  for (const { m, key } of keyed) {
    if (key === null) {
      out.push({ id: idOf(m), m, of: [m] });
      continue;
    }
    const all = groups.get(key);
    if (all === undefined) continue;
    groups.delete(key);
    const text = Array.from({ length: m.part?.of ?? 0 }, (_, i) => {
      const part = all.find((x) => x.part?.number === i + 1);
      return part === undefined ? "[…]" : part.text;
    }).join("");
    const times = all.flatMap((x) => x.time ?? []).sort();
    const whole = { ...m, text, unread: all.some((x) => x.unread), time: times[0] ?? null, part: null };
    out.push({ id: idOf(m), m: whole, of: all });
  }
  return out;
}

const two = (n: number) => String(n).padStart(2, "0");

/** A moment as this computer's clock had it, written as the phone's own times are (no zone). */
export function wallTime(at: number): string {
  const d = new Date(at);
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}T${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
}

/** A message of a conversation: a text, or a multimedia one. */
export type Said = { id: string; time: string | null; sent: boolean } & (
  { text: Text; mms?: never } | { mms: MultimediaMessage; text?: never }
);

/** A conversation: everything from and to one number. */
export interface Talk {
  /** Its place in the browser: the number as it compares; empty for what has none. */
  id: string;
  /** The number as it was first written. */
  number: string;
  /** Its messages, oldest first. */
  said: readonly Said[];
  unread: number;
}

/** Who a multimedia message is with: its sender, or the first it goes to. */
const withOf = (m: MultimediaMessage) => m.from ?? m.to[0] ?? "";

const isTemplate = (m: TextMessage) => m.template;

/** The texts and pictures of `texts` that the phone keeps to begin a message with, in its own order. */
export function templatesOf(texts: readonly TextMessage[]): Text[] {
  return joined(texts.filter(isTemplate));
}

/** The conversations of `texts` and `mms`: the last to have a message first, then what has no number. */
export function talksOf(texts: readonly TextMessage[], mms: readonly MultimediaMessage[]): Talk[] {
  const all: { number: string; said: Said; unread: boolean }[] = [
    ...joined(texts.filter((m) => !isTemplate(m))).map((t) => ({
      number: t.m.number,
      unread: t.m.unread,
      said: { id: t.id, time: t.m.time, sent: t.m.kind === "sent" || t.m.kind === "draft", text: t },
    })),
    ...mms.map((m) => ({
      number: withOf(m),
      unread: false,
      said: {
        id: m.id,
        time: m.at === undefined ? (m.time ?? null) : wallTime(m.at),
        sent: m.from === undefined,
        mms: m,
      },
    })),
  ];
  const talks: { id: string; number: string; said: Said[]; unread: number }[] = [];
  for (const x of all) {
    const d = digits(x.number);
    // a sender named by letters has no digits to compare
    const id = d === "" ? x.number : d;
    const at = talks.find((t) => t.id === id) ?? (d === "" ? undefined : talks.find((t) => sameNumber(t.id, id)));
    if (at === undefined) talks.push({ id, number: x.number, said: [x.said], unread: x.unread ? 1 : 0 });
    else {
      at.said.push(x.said);
      if (x.unread) at.unread += 1;
    }
  }
  const last = (t: { said: readonly Said[] }) => t.said.at(-1)?.time ?? "";
  for (const t of talks) t.said.sort((a, b) => (a.time ?? "").localeCompare(b.time ?? ""));
  talks.sort((a, b) => Number(a.id === "") - Number(b.id === "") || last(b).localeCompare(last(a)));
  return talks;
}

/** Where a conversation is still there after a listing changed. */
export function talkAt(talks: readonly Talk[], id: string): Talk | null {
  return talks.find((t) => t.id === id) ?? null;
}

/** What a text says, or what it holds instead. */
export function saidWords(s: Said): string {
  if (s.mms !== undefined)
    return s.mms.subject ?? s.mms.parts.find((p) => p.text !== undefined)?.text ?? "Multimedia message";
  const { m } = s.text;
  if (m.text !== "") return m.text;
  return m.picture !== null ? "A picture" : m.data ? "Data, not text" : "";
}

/** A message's parts as the browser's files, for their thumbnails, previews and saves; its layout left out. */
export function partsOf(m: MultimediaMessage): (PhoneFile & Pick<MultimediaPart, "text">)[] {
  return m.parts
    .filter((p) => p.kind !== "smil" || m.parts.length === 1)
    .map((p) => ({ ...p, group: "messages", folder: ["Messages", m.folder], crc: m.crc }));
}

/** Two times of the phone's clock in order, none last. */
function inTime(a: string | null, b: string | null): number {
  if (a === null || b === null) return Number(a === null) - Number(b === null);
  return a < b ? -1 : Number(a > b);
}

/** The calendar's entries in order: by their beginning, those without one last. */
export function eventsInOrder(events: Calendar["events"]): Calendar["events"] {
  return [...events].sort((a, b) => inTime(a.start, b.start));
}

/** The to-do list in order: what is not done first, each by when it is due. */
export function todosInOrder(todos: Calendar["todos"]): Calendar["todos"] {
  return [...todos].sort((a, b) => Number(a.done) - Number(b.done) || inTime(a.due, b.due));
}

/** The calls, the last first; those from before the phone's clock was set after them, list by list. */
export function callsInOrder(calls: readonly Call[]): Call[] {
  const dated = calls.filter((c) => c.time !== null);
  dated.sort((a, b) => (b.time ?? "").localeCompare(a.time ?? ""));
  return [...dated, ...calls.filter((c) => c.time === null)];
}

/** The contacts by name, those without one by their number, last. */
export function contactsInOrder(contacts: readonly Contact[]): Contact[] {
  const key = (c: Contact) => (c.name === "" ? (c.numbers[0]?.number ?? "") : c.name);
  return [...contacts].sort(
    (a, b) =>
      Number(a.name === "") - Number(b.name === "") || key(a).localeCompare(key(b), undefined, { numeric: true }),
  );
}

/** What a list is found by: a contact's name, numbers and addresses; a conversation's name, number and words. */
export function contactMatches(c: Contact, words: string): boolean {
  const w = words.trim().toLowerCase();
  const d = w.replace(/\D/g, "");
  return (
    [c.name, c.group, ...c.emails, ...c.addresses, ...c.notes].some((t) => t.toLowerCase().includes(w)) ||
    (d !== "" && c.numbers.some((n) => n.number.replace(/\D/g, "").includes(d)))
  );
}

/** What a call is found by: whom it was with, by name or number. */
export function callMatches(c: Call, words: string, nameOf: (number: string) => string): boolean {
  const w = words.trim().toLowerCase();
  const d = w.replace(/\D/g, "");
  return (
    [c.name, nameOf(c.number), c.number].some((x) => x.toLowerCase().includes(w)) ||
    (d !== "" && c.number.replace(/\D/g, "").includes(d))
  );
}

/** Two letters for a name: the first of its first and its last word. */
export function initials(name: string): string {
  const words = name.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w));
  const first = (w: string | undefined) => (w === undefined ? "" : (/[\p{L}\p{N}]/u.exec(w)?.[0] ?? ""));
  const last = words.length > 1 ? words.at(-1) : undefined;
  return `${first(words[0])}${first(last)}`.toLocaleUpperCase();
}

/** How many records a list holds, a text in parts once; null where it was not read. A template is no message. */
export function heldOf(list: PersonalList, found: Personal | null): number | null {
  if (found === null) return null;
  if (list === "contacts") return found.contacts?.length ?? null;
  if (list === "calls") return found.calls?.length ?? null;
  if (list === "messages")
    return found.messages === null ? null : joined(found.messages.filter((m) => !isTemplate(m))).length;
  const c = found.calendar;
  return c === null ? null : c.events.length + c.todos.length + c.notes.length;
}

/** What a save takes of a list or a conversation. */
export interface Taken {
  /** How many records, as the page counts them. */
  records: number;
  /** The templates beside them. */
  templates: number;
  /** The multimedia messages among them. */
  ids: string[];
  /** The rest; absent where there is none. */
  personal?: PersonalData;
}

const NONE: Personal = { contacts: null, messages: null, calendar: null, calls: null };
const dataOf = (found: Partial<Personal>): PersonalData => ({ found: { ...NONE, ...found }, lost: 0 });

/** What a save takes of `said` (a conversation, several, or none) and of `templates`; `contacts`: for the names. */
export function takenOfMessages(
  said: readonly Said[],
  templates: readonly Text[],
  contacts: readonly Contact[] | null,
): Taken {
  const texts = [...said.flatMap((s) => s.text?.of ?? []), ...templates.flatMap((t) => t.of)];
  return {
    records: said.length,
    templates: templates.length,
    ids: said.flatMap((s) => s.mms?.id ?? []),
    ...(texts.length === 0
      ? {}
      : { personal: dataOf({ messages: texts, contacts: contacts === null ? null : [...contacts] }) }),
  };
}

/** What a save takes of a list that is not the messages. */
export function takenOfList(
  list: Exclude<PersonalList, "messages">,
  found: Personal,
  contacts: Contact[] | null,
): Taken {
  const records = heldOf(list, found) ?? 0;
  const only = list === "calls" ? { calls: found.calls, contacts } : { [list]: found[list] };
  return { records, templates: 0, ids: [], ...(records === 0 ? {} : { personal: dataOf(only) }) };
}

const MAGIC: readonly [string, FileKindShown][] = [
  ["R0lGOD", "gif"],
  ["/9j/", "jpeg"],
  ["iVBORw", "png"],
  ["Qk", "bmp"],
];

/** What a contact's picture is, by the first characters of its Base64; null for another kind. */
export function pictureKind(base64: string): FileKindShown | null {
  return MAGIC.find(([start]) => base64.startsWith(start))?.[1] ?? null;
}

/** The bytes Base64 holds; none where it does not read. */
export function bytesOf(base64: string): Uint8Array<ArrayBuffer> {
  try {
    return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  } catch {
    return new Uint8Array();
  }
}

export const NO_NAME = "No name";

/** A conversation's name: the contact's, else the number, else that it has none. */
export function talkName(t: Pick<Talk, "number">, nameOf: (number: string) => string): string {
  return nameOf(t.number) || t.number || "Without a number";
}

/** Whether a conversation has `words` in its name, its number or what was said. */
export function talkMatches(t: Talk, words: string, nameOf: (number: string) => string): boolean {
  const w = words.trim().toLowerCase();
  return [talkName(t, nameOf), t.number, ...t.said.map(saidWords)].some((x) => x.toLowerCase().includes(w));
}

/** The templates, which are one row of the list: there where it or one of them has `words`. */
export function templatesFound(templates: readonly Text[], words: string): readonly Text[] {
  const w = words.trim().toLowerCase();
  return ["Templates", ...templates.map((t) => t.m.text)].some((x) => x.toLowerCase().includes(w)) ? templates : [];
}
