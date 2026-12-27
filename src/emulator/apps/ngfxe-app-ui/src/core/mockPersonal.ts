// SPDX-License-Identifier: MPL-2.0
// The demo phone's contacts, messages, calendar and calls: made up, read list by list as a phone's cable is. Their hard
// cases are the ones the pages must show: long names, other scripts, a text sent in parts, a picture message, one without
// a number. `personal=…` gives a read in another state.

import type {
  Call,
  CalendarEvent,
  Contact,
  CoreEvents,
  NoSim,
  Personal,
  PersonalData,
  PersonalKept,
  PersonalList,
  PersonalRow,
  SyncKept,
  TextMessage,
} from "./types";

/** The states a read may be asked in: `held` stops in the middle of each list, `waiting` waits for a PC tool to let go of the
 *  cable, `failed` is never answered, `empty` finds nothing, `new` what a phone has that is new (the templates that came
 *  with it), `own` a template of one's own among them, `short` misses the SIM card and some entries, `nosim` could not
 *  read the card. */
export const PERSONAL_STATES = ["held", "waiting", "failed", "empty", "new", "own", "short", "nosim"] as const;
export type PersonalDemo = (typeof PERSONAL_STATES)[number];

export function isPersonalDemo(v: string | null): v is PersonalDemo {
  return (PERSONAL_STATES as readonly (string | null)[]).includes(v);
}

/** A picture of 32 by 32 pixels as a GIF, for a contact. */
const FACE =
  "R0lGODdhIAAgAIIAAHiq0vTNqlo8KCgyRshGRgAAAAAAAAAAACwAAAAAIAAgAEAIoQABCBxIsKDBgwgLCljIsGHDhAgFBJg4YMBEihYnCoB4kIDHiyADeCTAsaRJkwtDqgyw8ORAiRNHjry40aTMmzhzutzp0qFPhjwB/PzJE+bKkDVPGj1KM+hSlUlP5pw6kiPVqzeDat3KleDDrkN9Og37dWdKpi3NPl2ZVunFiiDhajTLFCnPuiC14g2wlUBdkjxxgsQpFetUq4apJkyMlWBAADs=";

const contact = (location: number, name: string, number: string, more: Partial<Contact> = {}): Contact => ({
  keeper: "phone",
  location,
  name,
  numbers: number === "" ? [] : [{ kind: "general", number }],
  emails: [],
  addresses: [],
  urls: [],
  chats: [],
  notes: [],
  group: "",
  ...more,
});

const CONTACTS: Contact[] = [
  contact(1, "Anna Virtanen", "+15550101", {
    numbers: [
      { kind: "mobile", number: "+15550101" },
      { kind: "home", number: "+15550102" },
      { kind: "work", number: "+15550103" },
    ],
    emails: ["anna@example.com"],
    addresses: ["12 Harbour Road\nSeaside"],
    urls: ["www.example.com"],
    notes: ["Back from the lake on Monday."],
    group: "Family",
    picture: FACE,
  }),
  contact(2, "Mikko", "+15550110", { group: "Friends" }),
  contact(3, "Ольга Петрова", "+15550111"),
  contact(4, "李小龙", "+15550112"),
  contact(5, "The Harbour Boat Rental and Summer Cottages Company of Seaside, the office on the pier", "+15550113"),
  contact(6, "Dentist", "5550114"),
  contact(7, "Elena", "+15550115", { group: "Friends" }),
  contact(8, "George", "+15550116"),
  contact(9, "Hanna", "+15550117"),
  contact(10, "Ivan", "+15550118"),
  contact(11, "Work", "+15550119", { numbers: [{ kind: "work", number: "+15550119" }] }),
  contact(1, "Mum", "+15550120", { keeper: "sim" }),
  contact(2, "Voice mail", "123", { keeper: "sim" }),
];

const text = (location: number, number: string, words: string, time: string | null, more: Partial<TextMessage> = {}) =>
  ({
    keeper: "phone",
    folder: "Inbox",
    location,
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
  }) satisfies TextMessage;

const sent = { folder: "Sent items", kind: "sent" } as const;
/** In the phone's folder of templates; `came` with the phone, nobody having changed it. */
const template = { folder: "Templates", kind: "draft", template: true } as const;
const came = { ...template, prebuilt: true } as const;
const part = (number: number, of: number) => ({ part: { reference: 7, number, of } });

/** A heart of 24 by 16 pixels, for a picture message. */
const HEART = {
  width: 24,
  height: 16,
  rows: "AAAAB8HwD+P4H/f8P//+P//+P//+P//+H//8D//4B//wA//gAf/AAP+AAD4AAAgA",
};

const MESSAGES: TextMessage[] = [
  text(1, "+15550101", "Are you coming to the lake on Saturday?", "2004-12-05T10:12:00"),
  text(2, "+15550101", "Yes! What shall I bring?", "2004-12-05T10:15:00", sent),
  text(3, "+15550101", "Bread, and something warm. It is cold there in the evening.", "2004-12-05T10:17:00"),
  text(
    4,
    "5550101",
    "The boat is in the harbour until Monday, so we take it across and stay for the night, ",
    "2004-12-06T08:02:10",
    part(1, 2),
  ),
  text(5, "5550101", "then back with the first light. Tell Mikko to call me.", "2004-12-06T08:02:12", part(2, 2)),
  text(6, "+15550101", "", "2004-12-06T08:05:00", { picture: HEART }),
  text(7, "+15550110", "New phone, same me.", "2004-12-07T17:40:00", { unread: true }),
  text(8, "+15550110", "Call me when you see this", "2004-12-07T17:52:00", { unread: true, keeper: "sim" }),
  text(9, "+15550111", "Спасибо за фотографии!", "2004-12-02T12:00:00"),
  text(10, "+15550112", "周末见", "2004-11-28T19:30:00"),
  text(11, "INFO", "Your bill for November is ready.", "2004-12-01T06:00:00"),
  text(12, "+15550199", "", "2004-11-20T09:00:00", { data: true }),
  text(13, "+15550113", "We would like to book the red boat for", null, { folder: "Drafts", kind: "draft" }),
];

const TEMPLATES: TextMessage[] = [
  text(1, "", "I'm late. I'll be there at ", null, came),
  text(2, "", "Please call ", null, came),
  text(3, "", "I'm in a meeting. Call me later at ", null, came),
  text(4, "", "Meeting is cancelled.", null, came),
  text(5, "", "", null, { ...came, picture: HEART }),
  text(6, "", "See you at ", null, came),
];
/** One a person wrote, and one they changed. */
const OWN: TextMessage[] = [
  text(7, "", "The boat leaves at ", "2004-12-03T18:20:00", template),
  ...TEMPLATES.slice(0, 2),
  text(3, "", "I'm at the lake. Call me on Monday.", "2004-12-04T09:00:00", template),
  ...TEMPLATES.slice(3),
];

const event = (location: number, e: Partial<CalendarEvent>): CalendarEvent => ({
  location,
  kind: "memo",
  text: "",
  detail: "",
  start: null,
  end: null,
  alarm: null,
  repeat: null,
  times: 0,
  until: null,
  without: [],
  born: null,
  ...e,
});

const CALENDAR: NonNullable<Personal["calendar"]> = {
  events: [
    event(1, {
      kind: "meeting",
      text: "The boat, with the rental office",
      detail: "The pier",
      start: "2004-12-08T10:00:00",
      end: "2004-12-08T11:30:00",
      alarm: 30,
    }),
    event(2, { kind: "birthday", text: "Anna", start: "2004-12-14T00:00:00", repeat: "yearly", born: 1975, alarm: 0 }),
    event(3, { kind: "call", text: "Dentist", detail: "5550114", start: "2004-12-09T09:00:00" }),
    event(4, { kind: "memo", text: "At the lake", start: "2004-12-11T00:00:00", end: "2004-12-12T00:00:00" }),
    event(5, { kind: "reminder", text: "Water the plants", start: "2004-12-06T18:00:00", repeat: { hours: 168 } }),
  ],
  todos: [
    { location: 6, text: "Buy bread", due: "2004-12-10T12:00:00", priority: "high", done: false, alarm: null },
    { location: 7, text: "Send the photos to Olga", due: null, priority: "medium", done: true, alarm: null },
    { location: 8, text: "Find the tent", due: null, priority: "low", done: false, alarm: null },
  ],
  notes: [{ location: 9, text: "The key is under the third stone from the door.\nAsk Mikko about the dog." }],
};

/** What a phone that keeps it in its files has there: a day of every year with an alarm at an hour of it, and one that comes
 *  again until a day, another left out. */
const KEPT_CALENDAR: typeof CALENDAR = {
  ...CALENDAR,
  events: [
    ...CALENDAR.events.filter((e) => e.kind === "meeting" || e.kind === "memo"),
    event(10, {
      kind: "anniversary",
      text: "Moved to Seaside",
      start: "2002-12-11T00:00:00",
      repeat: "yearly",
      alarm: -480,
    }),
    event(11, {
      kind: "meeting",
      text: "Rowing",
      detail: "The boathouse",
      start: "2004-12-07T18:00:00",
      end: "2004-12-07T19:30:00",
      repeat: { hours: 168 },
      until: "2005-03-29T00:00:00",
      without: ["2004-12-28T18:00:00"],
      alarm: 60,
    }),
  ],
};

const call = (list: Call["list"], location: number, number: string, time: string | null, name = ""): Call => ({
  list,
  location,
  number,
  name,
  time,
});

const CALLS: Call[] = [
  call("missed", 1, "+15550110", "2004-12-07T17:35:00", "Mikko"),
  call("missed", 2, "", "2004-12-04T21:10:00"),
  call("received", 1, "+15550101", "2004-12-06T08:20:00", "Anna Virtanen"),
  call("received", 2, "+15550177", "2004-12-01T14:02:00"),
  call("dialled", 1, "+15550114", "2004-12-06T09:01:00", "Dentist"),
  call("dialled", 2, "+15550120", null, "Mum"),
];

const EMPTY: Personal = {
  contacts: [],
  messages: [],
  calendar: { events: [], todos: [], notes: [] },
  calls: [],
};
const ALL: Personal = {
  contacts: CONTACTS,
  messages: [...MESSAGES, ...TEMPLATES],
  calendar: CALENDAR,
  calls: CALLS,
};
/** What the operator's Sync service keeps once files are added on the demo: the phone's own contacts and calendar. */
export const DEMO_SYNCED: SyncKept = {
  contacts: CONTACTS.filter((c) => c.keeper === "phone"),
  calendar: { ...CALENDAR, notes: [] },
  files: [
    { name: "contacts.vcf", data_url: `data:text/vcard;base64,${btoa("BEGIN:VCARD\r\nEND:VCARD\r\n")}` },
    { name: "calendar.ics", data_url: `data:text/calendar;base64,${btoa("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n")}` },
  ],
  unsure: [],
  refused: [],
  deletions: [],
  short: false,
};
const NONE: Personal = { contacts: null, messages: null, calendar: null, calls: null };

const countOf = (list: PersonalList, of: Personal): number => {
  const c = of.calendar;
  return list === "calendar"
    ? (c?.events.length ?? 0) + (c?.todos.length ?? 0) + (c?.notes.length ?? 0)
    : (of[list]?.length ?? 0);
};

/** What a phone keeps in its files of it, with the SIM card's: `state` as a read's, of those that a listing has. */
export function keptPersonal(state?: PersonalDemo): PersonalKept[] {
  const row = (list: PersonalList, n: number) => ({ list, state: "ready" as const, done: n, total: n });
  // short: no card in it
  const out = state === "short" ? { no_sim: "out" as const } : {};
  const held = (r: Contact | TextMessage) => state !== "empty" && (state !== "short" || r.keeper !== "sim");
  const contacts = CONTACTS.filter(held);
  const messages = MESSAGES.filter(held);
  const calls = state === "empty" ? [] : CALLS;
  const calendar = state === "empty" ? EMPTY.calendar : KEPT_CALENDAR;
  if (state === "failed")
    return (["contacts", "messages", "calendar", "calls"] as const).map((list) => ({
      row: { ...row(list, 0), state: "failed", why: "This list can't be read from the phone's memory." },
    }));
  return [
    {
      row: row("contacts", contacts.length),
      found: { list: "contacts", found: { ...NONE, contacts }, ...out, lost: state === "short" ? 2 : 0 },
    },
    {
      row: row("messages", messages.length),
      found: { list: "messages", found: { ...NONE, messages }, ...out, lost: 0 },
    },
    {
      row: row("calendar", countOf("calendar", { ...NONE, calendar })),
      found: { list: "calendar", found: { ...NONE, calendar }, lost: 0 },
    },
    { row: row("calls", calls.length), found: { list: "calls", found: { ...NONE, calls }, lost: 0 } },
  ];
}

export interface DemoPersonalOptions {
  state?: PersonalDemo | undefined;
  /** Held still: a list is there at once. */
  still?: boolean | undefined;
  /** The phone gives a computer its own contacts, and not the SIM card's. */
  cardStays?: boolean | undefined;
}

type Emit = <E extends "personal" | "personalFound">(event: E, payload: CoreEvents[E]) => void;

export function demoPersonal(emit: Emit, o: DemoPersonalOptions) {
  const from =
    o.state === "empty"
      ? EMPTY
      : o.state === "new"
        ? { ...EMPTY, messages: TEMPLATES }
        : o.state === "own"
          ? { ...ALL, messages: [...MESSAGES, ...OWN] }
          : ALL;
  /** Why what the card has of `list` is not in it. */
  const noSim = (list: PersonalList): { no_sim?: NoSim } => {
    if (list !== "contacts" && list !== "messages") return {};
    if (o.state === "short") return { no_sim: "pin" };
    if (o.state === "nosim") return { no_sim: "unread" };
    return o.cardStays === true ? { no_sim: "not-given" } : {};
  };
  let rows: PersonalRow[] = [];
  const now = { stopped: false };
  const row = (list: PersonalList, r: Partial<PersonalRow>) => {
    rows = rows.map((x) => (x.list === list ? { ...x, ...r } : x));
    emit("personal", { rows });
  };
  const rest = (ms: number) =>
    o.still === true && o.state !== "held" ? Promise.resolve() : new Promise<void>((ok) => setTimeout(ok, ms));
  const until = async () => {
    while (!now.stopped) await new Promise<void>((ok) => setTimeout(ok, 50));
  };
  /** Reads a list; false: it was stopped. */
  const readOne = async (list: PersonalList): Promise<boolean> => {
    if (o.state === "waiting") {
      row(list, { why: "A PC tool has the cable. Reading waits until it disconnects." });
      await until();
    }
    if (o.state === "failed") {
      await rest(200);
      row(list, { state: "failed", why: "The phone didn't answer. It may be busy." });
      throw new Error("The phone didn't answer. It may be busy.");
    }
    const total = o.state === "held" ? 340 : countOf(list, from);
    for (let done = 0; done < total && !now.stopped; done += Math.max(1, Math.ceil(total / 10))) {
      row(list, { state: "reading", done, total });
      if (o.state === "held" && done >= 136) await until();
      await rest(o.state === "held" ? 900 : 90);
    }
    if (now.stopped) return false;
    const lost = o.state === "short" && list === "contacts";
    emit("personalFound", {
      list,
      found: { ...NONE, [list]: from[list] },
      ...noSim(list),
      lost: lost ? 2 : 0,
    });
    row(list, { state: "ready", done: total, total });
    return true;
  };
  return {
    async read(lists: readonly PersonalList[]): Promise<PersonalData> {
      now.stopped = false;
      rows = lists.map((list) => ({ list, state: "waiting", done: 0, total: 0 }));
      emit("personal", { rows });
      const data: PersonalData = { found: { ...NONE }, lost: 0 };
      for (const list of lists) {
        if (!(await readOne(list))) {
          rows = rows.map((r) =>
            r.state === "ready" ? r : { list: r.list, state: "stopped", done: r.done, total: r.total },
          );
          emit("personal", { rows });
          throw new DOMException("stopped", "AbortError");
        }
        Object.assign(data, noSim(list));
        data.found = { ...data.found, [list]: from[list] };
      }
      return data;
    },
    stop() {
      now.stopped = true;
    },
  };
}
