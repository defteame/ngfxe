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

/** The stand-in phone's one way: nothing to choose. */
export const SEND_DEMO_WAYS: SendWay[] = [{ via: "infrared", before: [STEP_WORDS] }];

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
  inbox: [...SENT, { stage: "sent", ask: { what: "inbox" }, late: false }],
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

/** A state the demo's file goes to and stays in; `several`: a queue of four files, each in its own. */
export type SendDemo = keyof typeof WAYS | "several";

/** Whether `queue=` names one of them. */
export const isSendDemo = (s: string | null): s is SendDemo =>
  s === "several" || (s !== null && Object.hasOwn(WAYS, s));

/** How long the stand-in stays in a state on its way, ms. */
const STAGE_MS = 900;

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
  const way = (): Stage[] => WAYS[demo === "several" ? "installed" : demo];
  const cancel = (i: ItemView) => {
    if (!ended(i)) go(i.id, [{ stage: "cancelling" }, { stage: "cancelled", words: "" }]);
  };
  const find = (id: number) => items.filter((i) => i.id === id);
  return {
    start() {
      if (items.length > 0) return;
      const app = item(next++, "Bomber.sis", "Bomber 2", "a Symbian app", TOTAL, checked);
      if (demo !== "several") {
        items = [app];
        go(app.id, way());
        return;
      }
      items = [
        { ...app, stage: { stage: "installed", words: INSTALLED_WORDS } },
        item(next++, "Alpine.jar", "Alpine Run", "a Java app", 96_400, {
          stage: "sent",
          ask: { what: "inbox" },
          late: false,
        }),
        item(next++, "Harbour.jpg", "Harbour.jpg", "a picture", 61_200, {
          stage: "sending",
          done: 14_280,
          total: 61_200,
        }),
        item(next++, "Scale.mid", "Scale.mid", "a ringtone", 4_100, checked),
      ];
      say();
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
          items = items.filter((i) => i.id !== cmd.item);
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
