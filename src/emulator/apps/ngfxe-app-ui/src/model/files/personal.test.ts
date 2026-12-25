// SPDX-License-Identifier: MPL-2.0
// Personal data as the page shows it: whose a number is, a text's parts put together, the conversations with the
// multimedia messages among them, and what a save takes.

import { describe, expect, it } from "vitest";

import type { Contact, MultimediaMessage, TextMessage } from "../../core/types";
import {
  callMatches,
  contactMatches,
  contactsInOrder,
  eventsInOrder,
  heldOf,
  initials,
  joined,
  namesOf,
  partsOf,
  pictureKind,
  saidWords,
  takenOfList,
  takenOfMessages,
  talkMatches,
  talkAt,
  talkName,
  templatesFound,
  templatesOf,
  talksOf,
  todosInOrder,
  wallTime,
} from "./personal";

const contact = (name: string, ...numbers: string[]): Contact => ({
  keeper: "phone",
  location: 1,
  name,
  numbers: numbers.map((number) => ({ kind: "general", number })),
  emails: [],
  addresses: [],
  urls: [],
  chats: [],
  notes: [],
  group: "",
});

let next = 0;
const text = (number: string, words: string, time: string | null, more: Partial<TextMessage> = {}): TextMessage => ({
  keeper: "phone",
  folder: "Inbox",
  location: ++next,
  kind: "received",
  unread: false,
  time,
  number,
  text: words,
  data: false,
  picture: null,
  part: null,
  template: false,
  prebuilt: false,
  ...more,
});

const at = new Date(2004, 11, 6, 9, 0, 0).getTime();
const mms: MultimediaMessage = {
  id: "m1",
  folder: "Inbox",
  from: "+15550101",
  to: [],
  cc: [],
  at,
  size: 10,
  marks: [],
  crc: 7,
  parts: [
    { id: "m1.0", name: "a.gif", kind: "gif", kind_by: "magic", size: 5, marks: [] },
    { id: "m1.1", name: "t.txt", kind: "text", kind_by: "extension", size: 2, marks: [], text: "Hi" },
    { id: "m1.2", name: "l.smil", kind: "smil", kind_by: "magic", size: 3, marks: [] },
  ],
};

describe("whose a number is", () => {
  it("compares two spellings by their digits, the whole number before one that only ends like it", () => {
    const name = namesOf([contact("Office", "5550101"), contact("Anna", "+1 555 0101", "00155502"), contact("", "77")]);
    expect(name("+15550101")).toBe("Anna");
    expect(name("005550101")).toBe("Office");
    // a short number is one person's only when it is the same
    expect(name("0101")).toBe("");
    expect(name("77")).toBe("");
    expect(name("INFO")).toBe("");
  });

  it("gives a name its letters", () => {
    expect(initials("Anna Virtanen")).toBe("AV");
    expect(initials("ольга")).toBe("О");
    expect(initials("(no) – 李")).toBe("N李");
    expect(initials("")).toBe("");
  });
});

describe("a text sent in parts", () => {
  const part = (number: number, of = 3) => ({ part: { reference: 5, number, of } });

  it("is one, in the first one's place, a part the phone does not hold marked", () => {
    const all = joined([
      text("1", "end", "2004-12-06T08:00:02", part(3)),
      text("1", "apart", null),
      text("1", "beginning ", "2004-12-06T08:00:01", { ...part(1), unread: true }),
    ]);
    expect(all.map((t) => t.m.text)).toEqual(["beginning […]end", "apart"]);
    expect(all[0]?.m).toMatchObject({ unread: true, time: "2004-12-06T08:00:01", part: null });
    expect(all[0]?.of).toHaveLength(2);
  });

  it("stays as it is where its numbers make no sense", () => {
    expect(joined([text("1", "a", null, part(4)), text("1", "b", null, part(1, 1))])).toHaveLength(2);
  });
});

describe("conversations", () => {
  const texts = [
    text("5550101", "Yes", "2004-12-06T10:00:00", { kind: "sent" }),
    text("+15550101", "Coming?", "2004-12-05T10:00:00", { unread: true }),
    text("INFO", "A bill", "2004-12-07T10:00:00"),
    text("", "Please call", null, { kind: "draft", template: true, prebuilt: true }),
    text("", "On my way", "2004-12-01T10:00:00", { kind: "draft", template: true }),
    text("", "Not sent yet", null, { kind: "draft" }),
  ];
  const talks = talksOf(texts, [mms]);
  const templates = templatesOf(texts);

  it("gather what is from and to one number, the multimedia messages among the texts, the last to write first", () => {
    expect(talks.map((t) => [t.number, t.unread])).toEqual([
      ["INFO", 0],
      ["5550101", 1],
      ["", 0],
    ]);
    expect(talks[1]?.said.map(saidWords)).toEqual(["Coming?", "Hi", "Yes"]);
    expect(talks[1]?.said.map((s) => s.sent)).toEqual([false, false, true]);
    expect(talks[1]?.said[1]?.time).toBe(wallTime(at));
    expect(wallTime(at)).toBe("2004-12-06T09:00:00");
  });

  it("have no template among them, a person's own or the phone's, but what the person wrote without a number", () => {
    const none = talkAt(talks, "");
    expect([none && talkName(none, () => ""), none?.said.map(saidWords)]).toEqual([
      "Without a number",
      ["Not sent yet"],
    ]);
    // in the phone's order
    expect(templates.map((t) => t.m.text)).toEqual(["Please call", "On my way"]);
    expect(heldOf("messages", { contacts: null, calendar: null, calls: null, messages: texts })).toBe(4);
    // one row, found by its name and by what is in it
    expect(["", "TEMPL", "way", "bill"].map((w) => templatesFound(templates, w).length)).toEqual([2, 2, 2, 0]);
  });

  it("are named by the contact, the number, or that there is none, and found by those and what was said", () => {
    const name = namesOf([contact("Anna", "+15550101")]);
    expect(talks.map((t) => talkName(t, name))).toEqual(["INFO", "Anna", "Without a number"]);
    expect(talks.filter((t) => talkMatches(t, "coming", name)).map((t) => t.number)).toEqual(["5550101"]);
    expect(talks.filter((t) => talkMatches(t, "ANN", name)).map((t) => t.number)).toEqual(["5550101"]);
  });

  it("are saved with every part of their texts, their multimedia messages and the templates beside them", () => {
    const all = talks.flatMap((t) => t.said);
    const anna = [contact("Anna", "+15550101")];
    const kept = takenOfMessages(all, templates.slice(1), anna);
    expect(kept).toMatchObject({ records: 5, templates: 1, ids: ["m1"] });
    expect(kept.personal?.found.messages?.map((m) => m.text).sort()).toEqual([
      "A bill",
      "Coming?",
      "Not sent yet",
      "On my way",
      "Yes",
    ]);
    expect(kept.personal?.found).toMatchObject({ contacts: anna, calls: null, calendar: null });
    // multimedia messages alone bring no page of texts
    expect(takenOfMessages(talksOf([], [mms])[0]?.said ?? [], [], null).personal).toBeUndefined();
  });
});

it("a message's parts are files without its layout, which is there only where it is all there is", () => {
  expect(partsOf(mms).map((p) => [p.name, p.group, p.folder, p.crc])).toEqual([
    ["a.gif", "messages", ["Messages", "Inbox"], 7],
    ["t.txt", "messages", ["Messages", "Inbox"], 7],
  ]);
  expect(partsOf({ ...mms, parts: mms.parts.slice(2) })).toHaveLength(1);
});

it("lists stand in order, what has no time or name last", () => {
  const b = { ...contact("Bea"), location: 2 };
  expect(contactsInOrder([contact("", "2"), b, contact("anna")]).map((c) => c.name)).toEqual(["anna", "Bea", ""]);
  const event = {
    kind: "memo" as const,
    detail: "",
    end: null,
    alarm: null,
    repeat: null,
    times: 0,
    until: null,
    without: [],
    born: null,
  };
  const events = [
    { ...event, location: 1, text: "none", start: null },
    { ...event, location: 2, text: "late", start: "2004-12-09T10:00:00" },
    { ...event, location: 3, text: "early", start: "2004-12-08T10:00:00" },
  ];
  expect(eventsInOrder(events).map((e) => e.text)).toEqual(["early", "late", "none"]);
  const todo = { priority: "low", alarm: null } as const;
  const todos = [
    { ...todo, location: 1, text: "done", due: "2004-12-01T00:00:00", done: true },
    { ...todo, location: 2, text: "some day", due: null, done: false },
    { ...todo, location: 3, text: "soon", due: "2004-12-10T00:00:00", done: false },
  ];
  expect(todosInOrder(todos).map((t) => t.text)).toEqual(["soon", "some day", "done"]);
  const found = { contacts: null, messages: null, calls: null, calendar: { events, todos, notes: [] } };
  expect([heldOf("calendar", found), heldOf("calls", found), heldOf("contacts", null)]).toEqual([6, null, null]);
  expect(takenOfList("calendar", found, null)).toMatchObject({ records: 6, personal: { found: { calls: null } } });
});

it("a call is found by whom it was with, named by the phone or by the contacts", () => {
  const c = { list: "missed", location: 1, number: "+15550101", name: "", time: null } as const;
  const name = namesOf([contact("Anna", "5550101")]);
  expect(["", "ann", "555-01", "mikko"].map((w) => callMatches(c, w, name))).toEqual([true, true, true, false]);
});

it("a contact is found by its name, its numbers however they are written, and its picture told by its bytes", () => {
  const c = { ...contact("Anna", "+1 555-0101"), emails: ["a@example.com"] };
  expect(["ann", "5550", "EXAMPLE"].map((w) => contactMatches(c, w))).toEqual([true, true, true]);
  expect(contactMatches(c, "bea")).toBe(false);
  expect([pictureKind("R0lGODdh"), pictureKind("/9j/4AAQ"), pictureKind("AAAA")]).toEqual(["gif", "jpeg", null]);
});
