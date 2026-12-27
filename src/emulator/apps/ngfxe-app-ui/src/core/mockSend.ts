// SPDX-License-Identifier: MPL-2.0
// The demo core's stand-in for a phone that takes files while it runs (`queue=<state>`): a program waits in the install
// queue as the phone starts and goes through the states a real one does, one after the other, up to the state asked
// for, where it stays. Held still (`still=1`) it stands there at once, for the shot matrix. The queue's commands work on
// it as on a real one, and a file given to it goes the same way; one put into a folder is only saved there.

import type { ContentView, ItemView, PhoneFolder, QueueCmd, SendWay } from "@ngfxe/core";

type Stage = ItemView["stage"];
type Why = Extract<Stage, { stage: "refused" }>["why"];

const TOTAL = 148_230;
/** The longest step a phone has its person do to turn infrared on. */
const STEP_WORDS = "Turn on infrared: Menu › Connect. › Infrared. It goes off after a minute.";
/** The longest step a phone has its person do with a program that came. */
const OPEN_WORDS = 'At "1 new message", press Exit. Open it in Messaging › Inbox, then answer its questions';
const INSTALLED_WORDS = "in the phone's menu";
/** What a phone that keeps files in its Inbox has its person do with an app, a card and any other file. */
const SHOW_APP = 'At "1 new message", press Show, then answer its questions';
const SHOW_CARD =
  'At "1 new message", press Show, then Options › Save business card. If the Inbox opens instead, open its first message';
const SHOW_FILE =
  'At "1 new message", press Show; its Options save it. If the Inbox opens instead, open its first message';

/** The stand-in phone's one way: nothing to choose. */
const ONE_WAY: SendWay[] = [{ via: "infrared", before: [STEP_WORDS] }];
/** The ways of one that takes them in order, nobody asked: its USB cable, then Bluetooth. */
const IN_ORDER: SendWay[] = [
  { via: "usb", before: [] },
  { via: "bluetooth", before: ["Turn on Bluetooth: Menu › Connect. › Bluetooth"] },
];
/** The ways of one that leaves them to its person. */
const TO_CHOOSE: SendWay[] = [
  { via: "cable", before: [] },
  { via: "infrared", before: ["Turn on infrared: Menu › Connectivity › Infrared"] },
];

const checked: Stage = { stage: "checked" };
const connecting: Stage = { stage: "connecting" };
const step: Stage = { stage: "waiting_link", words: STEP_WORDS, step: true };
const sending = (share: number): Stage => ({ stage: "sending", done: Math.round(TOTAL * share), total: TOTAL });
const asks = (ask: Extract<Stage, { stage: "waiting_phone" }>["ask"]): Stage => ({
  stage: "waiting_phone",
  words: "",
  ask,
});
const no = (why: Why, words = "", left = false): Stage => ({ stage: "refused", by: "phone", why, words, left });
const IN_INBOX: Stage = { stage: "sent", ask: { what: "inbox" }, late: false };
const SENT = [checked, connecting, sending(0.1), sending(0.43), sending(0.8)];

/** Each state's way there: its last is where the item stays. */
const WAYS = {
  waiting: [checked],
  connecting: [checked, connecting],
  step: [checked, connecting, step],
  first: [checked, connecting, { stage: "unnoticed" }],
  accept: [checked, connecting, asks({ what: "accept" })],
  code: [checked, connecting, asks({ what: "code", code: "1234" })],
  name: [checked, connecting, { stage: "name_taken", name: "Bomber.sis" }],
  sending: [checked, connecting, sending(0.1), sending(0.43)],
  saving: [...SENT, asks(null)],
  install: [...SENT, asks({ what: "install" })],
  inbox: [...SENT, IN_INBOX],
  list: [...SENT, asks({ what: "install" }), asks({ what: "list" })],
  installed: [
    ...SENT,
    asks({ what: "install" }),
    asks({ what: "list" }),
    { stage: "installed", words: INSTALLED_WORDS },
  ],
  sent: [
    ...SENT,
    asks({ what: "install" }),
    asks({ what: "list" }),
    { stage: "sent", ask: { what: "install" }, late: true },
  ],
  phone_off: [checked, no("phone_off")],
  no_answer: [checked, connecting, no("no_answer")],
  unnoticed: [checked, connecting, { stage: "unnoticed" }, no("unnoticed")],
  no_room: [checked, connecting, sending(0.1), no("no_room")],
  not_taken: [checked, connecting, no("not_taken", "It is made for another kind of phone.")],
  installer_open: [...SENT, no("installer_open")],
  declined: [...SENT, asks({ what: "install" }), no("declined")],
  stopped: [checked, connecting, sending(0.43), no("stopped", "", true)],
  broken: [checked, connecting, sending(0.43), no("stopped")],
  cancelling: [checked, connecting, sending(0.43), { stage: "cancelling" }],
  cancelled: [checked, connecting, sending(0.43), { stage: "cancelling" }, { stage: "cancelled", words: "" }],
} satisfies Record<string, Stage[]>;

/** A state the demo's file goes to and stays in, or a queue of files, each in a state of its own (`QUEUES`). */
export type SendDemo = keyof typeof WAYS | QueueDemo;

/** Whether `queue=` names one of them. */
export const isSendDemo = (s: string | null): s is SendDemo =>
  s !== null && (Object.hasOwn(QUEUES, s) || Object.hasOwn(WAYS, s));

/** The ways the stand-in phone of a state takes files by. */
export const sendDemoWays = (demo: SendDemo | undefined): SendWay[] =>
  demo === "many" || demo === "more" || demo === "mixed" ? IN_ORDER : demo === "ways" ? TO_CHOOSE : ONE_WAY;

/** How long the stand-in stays in a state on its way, ms. */
const STAGE_MS = 900;
/** How long after the phone's start `more` adds its two files, ms. */
const MORE_MS = 1500;

function item(id: number, name: string, title: string, kind: string, bytes: number, stage: Stage): ItemView {
  return {
    id,
    files: [name],
    title,
    kind,
    bytes,
    routes: [{ via: "infrared", words: "", before: [STEP_WORDS], after: name.endsWith(".sis") ? [OPEN_WORDS] : [] }],
    route: 0,
    stage,
    warnings: [],
  };
}

type Given = [name: string, title: string, kind: string, bytes: number];

/** `given` in `stage`, over the phone's USB cable. */
const byUsb = (id: number, [name, title, kind, bytes]: Given, stage: Stage, words = "Menu"): ItemView => ({
  ...item(id, name, title, kind, bytes, stage),
  routes: [{ via: "usb", words: `${words}, over the USB cable`, before: [], after: [] }],
});

/** `given` in `stage`, over infrared to the phone's Inbox, where its person does `after` with it. */
const toInbox = (id: number, [name, title, kind, bytes]: Given, after: string, stage: Stage = IN_INBOX): ItemView => ({
  ...item(id, name, title, kind, bytes, stage),
  routes: [{ via: "infrared", words: "Messaging › Inbox", before: [STEP_WORDS], after: [after] }],
});

const SIS = "a Symbian app (SIS)";
const JAR = "a Java app (MIDlet suite)";
const JPEG = "a JPEG picture";
/** Fifteen files as a person drops them at once: apps called otherwise than their files, one of them twice. */
const FIFTEEN: Given[] = [
  ["Harbour_Pilot_fixed.sis", "Harbour Pilot", SIS, 353_612],
  ["Lantern Walk v1.00.S60v2.sis", "Lantern Walk", SIS, 200_704],
  ["marsh_land-63117.sis", "Marshland", SIS, 81_510],
  ["Lantern Walk v1.00.S60v2.sis", "Lantern Walk", SIS, 200_704],
  ["ChessSix.jar", "Chess for Six", JAR, 118_330],
  ["Night_Ferry_1_2_0_s60_en_full_version.sis", "Night Ferry: the last crossing before winter", SIS, 1_482_240],
  ["Kite.jar", "Kite", JAR, 64_210],
  ["Orchard.jar", "Orchard Keeper", JAR, 96_400],
  ["tide-tables-2.sis", "Tide Tables", SIS, 148_230],
  ["Harbour.jpg", "Harbour.jpg", JPEG, 61_200],
  ["Lighthouse from the ferry, evening.jpg", "Lighthouse from the ferry, evening.jpg", JPEG, 88_420],
  ["Scale.mid", "Scale.mid", "a MIDI tone", 4_100],
  ["Ferry horn.mp3", "Ferry horn.mp3", "an MP3 sound", 412_800],
  ["Boat trip.3gp", "Boat trip.3gp", "a 3GP video clip", 734_100],
  ["Ada Lovelace.vcf", "Ada Lovelace.vcf", "a business card (vCard)", 212],
];
const nth = (n: number): Given => FIFTEEN[n] ?? ["file.bin", "file.bin", "a file", 1];
const MORE: Given[] = [
  ["Winter Garden 1.1.sis", "Winter Garden", SIS, 224_900],
  ["Quay.jpg", "Quay.jpg", JPEG, 57_340],
];

/** The queues: in `several` one of four is sent, in `many` the first of fifteen has its person's step, `more` adds two
 *  to fifteen whose first has the longest, `mixed` has some in every group, and in `ways` a phone with a way to choose
 *  sends by two at once. In `pictures` seventeen of one kind are in the phone's Inbox, in `kinds` files of several. */
const QUEUES = {
  several: (): ItemView[] => [
    item(1, "Bomber.sis", "Bomber 2", "a Symbian app", TOTAL, { stage: "installed", words: INSTALLED_WORDS }),
    item(2, "Alpine.jar", "Alpine Run", "a Java app", 96_400, { stage: "sent", ask: { what: "inbox" }, late: false }),
    item(3, "Harbour.jpg", "Harbour.jpg", "a picture", 61_200, { stage: "sending", done: 14_280, total: 61_200 }),
    item(4, "Scale.mid", "Scale.mid", "a ringtone", 4_100, checked),
  ],
  many: (): ItemView[] => FIFTEEN.map((f, i) => byUsb(i + 1, f, i === 0 ? asks({ what: "install" }) : checked)),
  more: (): ItemView[] => FIFTEEN.map((f, i) => byUsb(i + 1, f, i === 0 ? step : checked)),
  mixed: (): ItemView[] => {
    const at: [Given, Stage, string?][] = [
      [nth(2), { stage: "installed", words: INSTALLED_WORDS }],
      [nth(4), no("not_taken", "It is made for another kind of phone.")],
      [nth(9), { stage: "installed", words: "Harbour.jpg: in Gallery › Images" }, "Gallery › Images"],
      [nth(5), no("no_room")],
      [nth(11), { stage: "installed", words: "Scale.mid: in Gallery › Sound clips" }, "Gallery › Sound clips"],
      [nth(1), { stage: "sent", ask: { what: "install" }, late: true }],
      [nth(6), no("declined")],
      [nth(12), { stage: "sending", done: 177_504, total: 412_800 }, "Gallery › Sound clips"],
      [nth(8), checked],
      [nth(10), checked, "Gallery › Images"],
    ];
    return at.map(([given, stage, words], i) => byUsb(i + 1, given, stage, words));
  },
  pictures: (): ItemView[] =>
    Array.from({ length: 17 }, (_, i) => {
      const name = `Harbour ${String(i + 1)}.jpg`;
      return toInbox(i + 1, [name, name, JPEG, 61_200 + 1_730 * i], SHOW_FILE);
    }),
  kinds: (): ItemView[] => {
    const at: [given: Given, after: string, stage?: Stage][] = [
      [nth(9), SHOW_FILE],
      [nth(10), SHOW_FILE],
      [nth(7), SHOW_APP],
      [nth(4), SHOW_APP],
      [nth(12), SHOW_FILE, no("declined")],
      [nth(14), SHOW_CARD],
      [nth(11), SHOW_FILE],
      [MORE[1] ?? nth(9), SHOW_FILE],
      [nth(13), SHOW_FILE, { stage: "sending", done: 322_460, total: 734_100 }],
    ];
    return at.map(([given, after, stage], i) => toInbox(i + 1, given, after, stage));
  },
  ways: (): ItemView[] => {
    const two = (i: ItemView, route: number): ItemView => ({
      ...i,
      routes: [
        { via: "cable", words: "Gallery › Images (cable)", before: [], after: [] },
        { via: "infrared", words: "Gallery › Images (infrared)", before: [], after: [] },
      ],
      route,
    });
    const app = byUsb(2, nth(4), { stage: "sending", done: 50_880, total: 118_330 });
    const words = "Turn on infrared: Menu › Connectivity › Infrared";
    return [
      two(byUsb(1, nth(9), { stage: "waiting_link", words, step: true }), 1),
      { ...app, routes: [{ via: "cable", words: "Applications › Games (cable)", before: [], after: [] }] },
      two(byUsb(3, nth(10), checked), 1),
      {
        ...two(byUsb(4, nth(13), checked), 0),
        warnings: ["Sending it over the cable takes about 11 minutes."],
      },
    ];
  },
} satisfies Record<string, () => ItemView[]>;
type QueueDemo = keyof typeof QUEUES;

/** `i` put into the folder of these `words`: the phone keeps it there and opens nothing. */
const keptIn = (i: ItemView, words: string): ItemView => ({
  ...i,
  routes: [{ via: "infrared", words, before: [], after: [], kept: true }],
});

/** The way of a file given: installed, or saved in the folder it was put into. */
function wayOf(i: ItemView): Stage[] {
  const route = i.routes[0];
  if (route?.kept !== true) return WAYS.installed;
  return [...SENT, asks(null), { stage: "installed", words: `${i.title}: in ${route.words}` }];
}

const ended = (i: ItemView) => ["installed", "sent", "refused", "cancelled"].includes(i.stage.stage);

/** The stand-in phone's queue. */
export interface SendQueue {
  /** The phone runs: the demo's file begins. */
  start(): void;
  /** `folder`: the phone's that they are put into. */
  install(files: File[], folder?: PhoneFolder): void;
  command(cmd: QueueCmd): void;
}

export function sendQueue(demo: SendDemo, still: boolean, post: (view: ContentView) => void): SendQueue {
  let items: ItemView[] = [];
  let next = 1;
  /** Counted up at each new way of an item: a way begun before it goes no further. */
  const turns = new Map<number, number>();
  const say = () => {
    post({ phone: "Demo Phone", items: items.map((i) => ({ ...i })) });
  };
  const put = (id: number, stage: Stage) => {
    // the ways count in the demo program's bytes
    const own = (i: ItemView): Stage =>
      stage.stage === "sending"
        ? { stage: "sending", done: Math.round((stage.done * i.bytes) / TOTAL), total: i.bytes }
        : stage;
    items = items.map((i) => (i.id === id ? { ...i, stage: own(i) } : i));
    say();
  };
  const go = (id: number, way: Stage[]) => {
    const turn = (turns.get(id) ?? 0) + 1;
    turns.set(id, turn);
    const [now, ...rest] = still ? way.slice(-1) : way;
    if (!now) return;
    put(id, now);
    const on = (left: Stage[]) => {
      const [stage, ...more] = left;
      if (!stage) return;
      setTimeout(() => {
        if (turns.get(id) !== turn || !items.some((i) => i.id === id)) return;
        put(id, stage);
        on(more);
      }, STAGE_MS);
    };
    on(rest);
  };
  const cancel = (i: ItemView) => {
    if (!ended(i)) go(i.id, [{ stage: "cancelling" }, { stage: "cancelled", words: "" }]);
  };
  const find = (id: number) => items.filter((i) => i.id === id);
  return {
    start() {
      if (items.length > 0) return;
      if (!(demo in QUEUES)) {
        const app = item(next++, "Bomber.sis", "Bomber 2", "a Symbian app", TOTAL, checked);
        items = [app];
        go(app.id, WAYS[demo as keyof typeof WAYS]);
        return;
      }
      items = QUEUES[demo as QueueDemo]();
      next = items.length + 1;
      say();
      if (demo !== "more") return;
      setTimeout(() => {
        items = [...items, ...MORE.map((f) => byUsb(next++, f, checked))];
        say();
      }, MORE_MS);
    },
    install(files, folder) {
      const given = files
        .map((f) => item(next++, f.name, f.name, "a file", f.size, checked))
        .map((i) => (folder ? keptIn(i, folder.held.words) : i));
      items = [...items, ...given];
      for (const i of given) go(i.id, wayOf(i));
    },
    command(cmd) {
      switch (cmd.op) {
        case "cancel":
          find(cmd.item).forEach(cancel);
          return;
        case "cancel_all":
          items.forEach(cancel);
          return;
        case "clear":
          items = items.filter((i) => !ended(i));
          break;
        case "remove":
          // as the core's: not one at work
          items = items.filter((i) => i.id !== cmd.item || !(ended(i) || i.stage.stage === "checked"));
          break;
        case "retry":
          find(cmd.item)
            .filter(ended)
            .forEach((i) => {
              go(i.id, wayOf(i));
            });
          return;
        case "name":
          find(cmd.item).forEach((i) => {
            go(i.id, wayOf(i).slice(2));
          });
          return;
        case "listed":
          find(cmd.item).forEach((i) => {
            if (i.stage.stage !== "sent") return;
            put(i.id, cmd.there ? { stage: "installed", words: INSTALLED_WORDS } : { ...i.stage, late: true });
          });
          return;
        case "prefer":
        case "route":
          return;
      }
      say();
    },
  };
}
