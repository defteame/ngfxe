// SPDX-License-Identifier: MPL-2.0
import { describe, expect, it } from "vitest";

import type { FilesView, PhoneApp, PhoneFolder } from "../../core/types";
import type { Listed } from "./apps";
import { ALL_FILES } from "./listing";
import {
  alarmWords,
  appFacts,
  countAt,
  deletedKept,
  deletedKinds,
  deleteWords,
  instanceHolds,
  unitsKept,
  eventWhen,
  lastReadWords,
  listedWords,
  listingWords,
  messagesWords,
  momentWords,
  phoneDate,
  putApps,
  putWords,
  readingWords,
  recoverable,
  repeatWords,
  saveAllWords,
  savedGoes,
  savedToWords,
  saveSomeWords,
  saveWords,
  savingWords,
  shortOf,
  staysWords,
  exportShort,
  timeLeft,
  undeletable,
  waitingWords,
} from "./words";

const AT = new Date(2026, 11, 7, 10, 42, 31).getTime();
const view = (v: Partial<FilesView>): FilesView => ({
  key: "",
  state: "ready",
  source: "kept",
  prebuilt: true,
  files: [],
  at: AT,
  ...v,
});

describe("when the files were read", () => {
  it("is to the second beside a running phone, with its day where not today", () => {
    expect(momentWords(AT, AT, true)).toBe("10:42:31");
    expect(momentWords(AT, AT + 60_000, false)).toBe("10:42");
    expect(momentWords(AT, new Date(2026, 11, 9).getTime(), false)).toBe("7 Dec 10:42");
    expect(momentWords(AT, new Date(2027, 0, 1).getTime(), false)).toBe("7 Dec 2026 10:42");
  });

  it("stands under Refresh: a running phone's last reading, a stopped one's last keep", () => {
    const now = AT + 1000;
    expect(listedWords(view({}), now, true)).toBe("Last read 10:42:31");
    expect(listedWords(view({ source: "session" }), now, true)).toBe("Last read 10:42:31");
    expect(listedWords(view({}), now, false)).toBe("Last kept 10:42");
    expect([listedWords(null, now, true), listedWords(view({ state: "reading" }), now, true)]).toEqual([null, null]);
    expect(lastReadWords(AT, now, false)).toBe("Last read 10:42");
  });

  it("is said where the files are not simply the phone's as they are", () => {
    expect([listingWords(view({})), listingWords(view({ source: "session" }))]).toEqual([null, null]);
    expect(listingWords(view({ source: "other_tab" }))).toMatch(/^It runs in another tab/);
    expect(listingWords(view({ source: "image" }))).toMatch(/^The phone has not run yet/);
    expect(listingWords(view({ state: "after_snapshot" }))).toBe("The phone went back to a snapshot. Reading again…");
    expect(listingWords(view({ state: "after_restart" }))).toBe("The phone restarted. Reading again…");
    expect(listingWords(null)).toBe("Reading…");
  });
});

describe("an action's words", () => {
  it("end in … where the host asks where first", () => {
    expect([saveWords(false, false), saveWords(true, false), saveWords(false, true)]).toEqual([
      "Save",
      "Save again",
      "Save…",
    ]);
    const photos = { at: "group", group: "photos" } as const;
    const apps = { at: "group", group: "apps" } as const;
    const app: PhoneApp = { id: "1", name: "Golf", files: ["1"], size: 1, marks: [], crc: 1 };
    const [file, one] = [{}, { app }];
    expect([saveSomeWords(photos, [file], false), saveSomeWords(photos, [file, file, file], true)]).toEqual([
      "Save 1 file",
      "Save 3 files…",
    ]);
    expect([
      saveSomeWords(apps, [one], false),
      countAt(apps, [one, one, one]),
      countAt(apps, []),
      countAt(ALL_FILES, [one, file, file]),
    ]).toEqual(["Save 1 app", "3 apps", "0 apps", "3 files"]);
    // beside the apps, a file one is installed from is a file
    expect([countAt(apps, [one, file]), countAt(apps, [file, file])]).toEqual(["1 app, 1 file", "2 files"]);
    expect([saveAllWords(false), saveAllWords(true)]).toEqual(["Save all", "Save all…"]);
  });

  it("say where the host's save dialog put a copy: its folder, then its name", () => {
    expect(savedToWords(String.raw`C:\Users\me\Downloads\sound-lle-20261209-092732.wav`)).toBe(
      String.raw`Saved to C:\Users\me\Downloads as sound-lle-20261209-092732.wav`,
    );
    expect(savedToWords("/home/me/Downloads/skin-front.svg")).toBe("Saved to /home/me/Downloads as skin-front.svg");
    // a root keeps its separator; a bare name says only its name
    expect(savedToWords(String.raw`D:\x.wav`)).toBe(String.raw`Saved to D:\ as x.wav`);
    expect(savedToWords("/x.wav")).toBe("Saved to / as x.wav");
    expect(savedToWords("x.wav")).toBe("Saved as x.wav");
  });

  it("say how far a save has come, and what it waits for", () => {
    expect(savingWords({ done: 11, of: 46 })).toBe("Saving 12 of 46 files");
    expect(savingWords({ done: 46, of: 46 })).toBe("Saving 46 of 46 files");
    expect(waitingWords([])).toBeNull();
    expect(waitingWords(["Image012.jpg"])).toBe("Image012.jpg is being written. It is saved at the next keep.");
  });
});

it("a delete asks by the names of a few files or by how many of each kind, and says what is left", () => {
  const f = (name: string | null, group: "photos" | "sounds" | "apps" = "photos", kind: "jpeg" | "3gp" = "jpeg") => ({
    ...(name === null ? {} : { name }),
    kind,
    group,
  });
  expect(deleteWords([f("Image001.jpg")])).toBe("Delete Image001.jpg from the phone?");
  expect(deleteWords([f("a"), f(null)])).toBe("Delete a and a file without a name from the phone?");
  const three = [f("a"), f("b"), f("c", "sounds")];
  expect([deleteWords(three), deletedKinds(three)]).toEqual(["Delete a, b and c from the phone?", null]);
  const photos = [f("a"), f("b"), f("c"), f("d")];
  expect([deleteWords(photos), deletedKinds(photos)]).toEqual(["Delete 4 photos from the phone?", null]);
  const mixed = [...photos, f("e", "photos", "3gp"), f("g", "sounds"), f("h", "apps"), f("i", "apps")];
  expect([deleteWords(mixed), deletedKinds(mixed)]).toEqual([
    "Delete 8 files from the phone?",
    "4 photos, 1 video, 1 sound and 2 apps and games.",
  ]);
  expect([deletedKept([f("a")]), deletedKept(three)]).toEqual([
    "Snapshots taken before keep it, and it can still be recovered from the phone's memory.",
    "Snapshots taken before keep them, and they can still be recovered from the phone's memory.",
  ]);
  // on the memory card: deleted from the card, and recovered from it; on both, from both
  const song = { ...f("Song.mp3", "sounds"), folder: ["Memory card", "Music files"] };
  const photo = { ...f("Image001.jpg"), folder: ["Gallery", "Images"] };
  expect([deleteWords([song]), deletedKept([song])]).toEqual([
    "Delete Song.mp3 from the memory card?",
    "Snapshots taken before keep it, and it can still be recovered from the memory card.",
  ]);
  expect([deleteWords([song, photo]), deletedKept([song, photo])]).toEqual([
    "Delete Song.mp3 and Image001.jpg from the phone and its memory card?",
    "Snapshots taken before keep them, and they can still be recovered from the phone's memory and its memory card.",
  ]);
  // the same of a phone that shows its drives
  expect([
    deleteWords([{ ...song, folder: ["Memory card (E:)"] }]),
    deleteWords([{ ...photo, folder: ["Phone memory (C:)", "Nokia"] }]),
  ]).toEqual(["Delete Song.mp3 from the memory card?", "Delete Image001.jpg from the phone?"]);
  const left: Listed = { ...f("a"), id: "a", kind_by: "magic", size: 1, marks: [], folder: [], crc: 1 };
  expect([undeletable([]), savedGoes([left])]).toEqual([null, null]);
  expect(undeletable([left, left])).toMatch(/^2 files can't be deleted/);
});

it("an app goes with what it saved, and one that can't be deleted says so", () => {
  const app = (kind?: PhoneApp["kind"]): Listed => ({
    id: "a",
    name: "Chess",
    kind: "jar",
    kind_by: "magic",
    group: "apps",
    folder: [],
    size: 2048,
    marks: [],
    crc: 1,
    app: {
      id: "a",
      name: "Chess",
      vendor: "Anna",
      files: ["a"],
      size: 2048,
      marks: [],
      crc: 1,
      ...(kind === undefined ? {} : { kind }),
    },
  });
  expect([savedGoes([app("game")]), savedGoes([app("app")]), savedGoes([app("app"), app("game")])]).toEqual([
    "What it saved goes too, scores for example.",
    "What it saved goes too.",
    "What they saved goes too, scores for example.",
  ]);
  expect([undeletable([app()]), undeletable([app(), app()])]).toEqual([
    "One app can't be deleted here.",
    "2 apps can't be deleted here.",
  ]);
  const { app: chess } = app();
  if (chess === undefined) throw new Error("no app");
  expect(appFacts({ ...chess, version: "2.3" }, (n) => `${String(n)} B`)).toEqual(["Anna", "2.3", "2048 B"]);
});

describe("a read of personal data", () => {
  const row = { list: "messages", state: "reading", done: 120, total: 340 } as const;

  it("says how far it is and, once there is a pace to go by, how long it still takes", () => {
    expect(readingWords({ ...row, total: 0 }, [])).toBe("Reading messages…");
    // the templates are read with the messages: they are not counted as those
    expect(readingWords(row, [{ at: 0, done: 120 }])).toBe("120 of 340");
    expect(readingWords({ ...row, list: "contacts" }, [])).toBe("120 of 340 contacts");
    expect([messagesWords(1, 20), messagesWords(0, 1), messagesWords(0, 0)]).toEqual([
      "1 message · 20 templates",
      "1 template",
      null,
    ]);
    const pace = [
      { at: 0, done: 110 },
      { at: 10_000, done: 120 },
    ];
    expect(readingWords(row, pace)).toBe("120 of 340 · about 4 min left");
    expect(timeLeft(pace, 150)).toBe("under a minute left");
    expect(timeLeft([pace[0] ?? { at: 0, done: 0 }, { at: 2000, done: 119 }], 340)).toBeNull();
    expect(readingWords({ ...row, state: "waiting", why: "The phone is still starting." }, [])).toBe(
      "The phone is still starting.",
    );
  });

  it("says what it missed", () => {
    expect(shortOf({ lost: 0 })).toEqual([]);
    expect(shortOf({ no_sim: "pin", lost: 1 })).toEqual([
      "The SIM card's PIN has not been given. This is what the phone itself keeps.",
      "1 entry could not be read.",
    ]);
    // a card that is there and stays the phone's own is no fault
    expect(shortOf({ no_sim: "not-given", lost: 0 })).toEqual([
      "This phone doesn't share the contacts on its SIM card with a computer. This is what the phone itself keeps.",
    ]);
    const none = { contacts: null, messages: null, calendar: null, calls: null };
    expect(exportShort({ found: none, no_sim: "not-given", lost: 0 })).toEqual([
      "This phone doesn't share the contacts on its SIM card with a computer, so they aren't in the export.",
    ]);
    // one reason, never two
    expect(shortOf({ no_sim: "out", lost: 0 })[0]).not.toContain("PIN");
    expect(exportShort({ found: none, no_sim: "unread", lost: 2 })).toEqual([
      "The SIM card could not be read, so what the card keeps is not in the export.",
      "2 entries could not be read.",
    ]);
    // a list of which nothing could be read, and one with some of its entries
    const some = { ...none, messages: [], calendar: { events: [], todos: [], notes: [{ location: 1, text: "Milk" }] } };
    expect(exportShort({ found: some, lost: 3, unread: ["contacts", "messages", "calendar"] })).toEqual([
      "Contacts could not be read.",
      "Text messages could not be read.",
      "3 entries could not be read.",
    ]);
  });
});

it("a calendar entry says when, how often and when the phone calls", () => {
  const day = (start: string, end: string | null, kind: "meeting" | "memo" | "birthday" | "anniversary") =>
    eventWhen({ kind, start, end });
  expect(day("2004-12-08T10:00:00", "2004-12-08T11:30:00", "meeting")).toBe("8 Dec 2004 10:00 – 11:30");
  expect(day("2004-12-08T22:00:00", "2004-12-09T01:00:00", "meeting")).toBe("8 Dec 2004 22:00 – 9 Dec 2004 01:00");
  expect(day("2004-12-11T00:00:00", "2004-12-12T00:00:00", "memo")).toBe("11 Dec 2004 – 12 Dec 2004");
  expect(day("2004-12-14T00:00:00", "2004-12-14T00:00:00", "birthday")).toBe("14 Dec 2004");
  expect(day("2004-12-14T00:00:00", null, "anniversary")).toBe("14 Dec 2004");
  expect([phoneDate(null), phoneDate("2004-12-14T08:05:00")]).toEqual(["", "14 Dec 2004 08:05"]);
  type Often = { hours: number } | "monthly" | "yearly" | null;
  const every = (repeat: Often, until: string | null = null, without: string[] = []) =>
    repeatWords({ kind: "memo", repeat, until, without });
  expect([24, 168, 336, 72, 36].map((hours) => every({ hours }))).toEqual([
    "Every day",
    "Every week",
    "Every two weeks",
    "Every 3 days",
    "Every 36 hours",
  ]);
  const yearly = (kind: "birthday" | "anniversary", without: string[] = []) =>
    repeatWords({ kind, repeat: "yearly", until: null, without });
  expect([every("monthly"), every(null), yearly("birthday"), yearly("anniversary")]).toEqual([
    "Every month",
    null,
    null,
    null,
  ]);
  const [last, one, other] = ["2005-03-29T00:00:00", "2004-12-14T18:00:00", "2004-12-28T18:00:00"];
  expect([every({ hours: 24 }, last), every("yearly", last, [one, other]), yearly("anniversary", [one])]).toEqual([
    "Every day until 29 Mar 2005",
    "Every year until 29 Mar 2005, not on 14 Dec 2004, 28 Dec 2004",
    "Every year, not on 14 Dec 2004",
  ]);
  expect([null, 0, 15, 120, 1440, -540].map((minutes) => alarmWords(minutes))).toEqual([
    null,
    "Alarm",
    "Alarm 15 min before",
    "Alarm 2 h before",
    "Alarm 1 day before",
    "Alarm at 09:00",
  ]);
  // of an entry that counts from the beginning of its day
  expect([-480, 0, 900, 1440, 2370].map((minutes) => alarmWords(minutes, true))).toEqual([
    "Alarm at 08:00",
    "Alarm at 00:00",
    "Alarm at 09:00 the day before",
    "Alarm at 00:00 the day before",
    "Alarm at 08:30, 2 days before",
  ]);
});

it("an exported instance says its memory cards go along, and that files deleted can be recovered from them", () => {
  expect(instanceHolds("My 6230", 0)).toBe(
    "My 6230 as one file, with its memory and its settings. Import it to have the phone back.",
  );
  expect(instanceHolds("My 6230", 1)).toBe(
    "My 6230 as one file, with its memory, its memory card and its settings. Import it to have the phone back.",
  );
  expect(instanceHolds("My 6230", 2)).toBe(
    "My 6230 as one file, with its memory, its memory cards and its settings. Import it to have the phone back.",
  );
  expect([recoverable(0), recoverable(1), recoverable(2)]).toEqual([
    "Files deleted on the phone can still be recovered from its memory.",
    "Files deleted on the phone can still be recovered from its memory and its memory card.",
    "Files deleted on the phone can still be recovered from its memory and its memory cards.",
  ]);
});

it("keeps every number on one line with its unit", () => {
  const nb = String.fromCharCode(0xa0);
  expect(unitsKept("The files need 40.0 MB and the memory card has 27.7 MB free.")).toBe(
    `The files need 40.0${nb}MB and the memory card has 27.7${nb}MB free.`,
  );
  expect(unitsKept("512 B, 14.3 KB, 1.2 GB; 3 files")).toBe(`512${nb}B, 14.3${nb}KB, 1.2${nb}GB; 3 files`);
});

describe("the lists a phone gives a computer", () => {
  it("names those that stay on it, and nothing where it gives them all", () => {
    expect(staysWords(["contacts", "messages", "calendar", "calls"])).toBeNull();
    expect(staysWords(["contacts"])).toBe(
      "Its messages, calendar and calls stay on the phone: it doesn't give them to a computer.",
    );
    expect(staysWords(["contacts", "messages", "calls"])).toBe(
      "Its calendar stays on the phone: it doesn't give it to a computer.",
    );
  });
});

describe("what was put on the memory card", () => {
  const WAY = "Menu › Files";
  const said = (put: string[], runs = true, folders: PhoneFolder[] = []) => putWords(put, WAY, runs, folders);

  it("is where it lies, by the phone's own name of the folder, and the way to it", () => {
    expect(said(["Images/Lake.jpg"])).toBe(
      "Lake.jpg is on the memory card, in Images. To open it on the phone: Menu › Files.",
    );
    const clips = { path: ["Sounds"], words: "Memory card › Sound clips", card: true };
    expect(said(["Sounds/Bell.mp3"], true, [{ folder: ["Memory card", "Sound clips"], held: clips }])).toBe(
      "Bell.mp3 is on the memory card, in Sound clips. To open it on the phone: Menu › Files.",
    );
    expect(said(["Images/Lake.jpg", "Notes.txt"])).toBe(
      "2 files are on the memory card. To open them on the phone: Menu › Files.",
    );
    expect(said(["Notes.txt"], false)).toBe(
      "Notes.txt is on the memory card. To open it, start the phone: Menu › Files.",
    );
  });

  it("has an app in it where a Java or a Symbian one is among it", () => {
    expect(putApps(["Images/Lake.jpg", "Chess.SIS"])).toBe(true);
    expect(putApps(["Game.jar", "Game.jad"])).toBe(true);
    expect(putApps(["Images/Lake.jpg", "Game.jad"])).toBe(false);
  });

  it("says which of it is installed there, a JAD's JAR for it", () => {
    expect(said(["Chess.SIS"])).toBe(
      "Chess.SIS is on the memory card. To install it, open it on the phone: Menu › Files.",
    );
    expect(said(["Game.jar", "Chess.sis"])).toBe(
      "2 files are on the memory card. To install them, open them on the phone: Menu › Files.",
    );
    expect(said(["Game.jar", "Game.jad"])).toBe(
      "2 files are on the memory card. To install Game.jar, open it on the phone: Menu › Files.",
    );
    expect(said(["a.jar", "b.jar", "c.jar", "d.jar", "Images/e.jpg"])).toBe(
      "5 files are on the memory card. To install the apps, open them on the phone: Menu › Files.",
    );
    expect(said(["Game.jar"], false)).toBe(
      "Game.jar is on the memory card. To install it, start the phone and open it there: Menu › Files.",
    );
  });
});
