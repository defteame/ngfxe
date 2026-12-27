// SPDX-License-Identifier: MPL-2.0
// The card beside the phone, sorted (`./queue.ts`): which file stands over the list, the groups and their order, what a
// row says where its heading doesn't, and what takes a file back.

import { describe, expect, it } from "vitest";

import type { ItemView } from "../../core/types";
import {
  addedWords,
  againHelps,
  cancelCmds,
  endedWords,
  hintsAbove,
  itemFacts,
  ownNames,
  rowSays,
  sorted,
  symbolOf,
} from "./queue";

type Stage = ItemView["stage"];
type Why = Extract<Stage, { stage: "refused" }>["why"];

const APP: ItemView = {
  id: 1,
  files: ["Bomber.sis"],
  title: "Bomber 2",
  kind: "a Symbian app",
  bytes: 148_230,
  routes: [{ via: "usb", words: "Menu, over the USB cable", before: [], after: [] }],
  route: 0,
  stage: { stage: "checked" },
  warnings: [],
};
const PICTURE: ItemView = { ...APP, files: ["Harbour.jpg"], title: "Harbour.jpg", kind: "a JPEG picture" };

const CHECKED: Stage = { stage: "checked" };
const SENDING: Stage = { stage: "sending", done: 1, total: 2 };
const TURN: Stage = { stage: "waiting_phone", words: "", ask: { what: "install" } };
const INBOX: Stage = { stage: "sent", ask: { what: "inbox" }, late: false };
const DONE: Stage = { stage: "installed", words: "" };
const CANCELLED: Stage = { stage: "cancelled", words: "" };
const no = (why: Why, words = ""): Stage => ({ stage: "refused", by: "phone", why, words, left: false });

const queue = (...stages: Stage[]) => stages.map((stage, k) => ({ ...APP, id: k + 1, stage }));
const ids = (items: readonly ItemView[]) => items.map((i) => i.id);
const nowOf = (...stages: Stage[]) => sorted(queue(...stages)).now?.id ?? null;

describe("the file over the list", () => {
  it("is the one that needs its person, else the one being sent, else any at work, else the next", () => {
    expect(nowOf(CHECKED, SENDING, TURN)).toBe(3);
    expect(nowOf(CHECKED, { stage: "connecting" }, SENDING)).toBe(3);
    expect(nowOf(CHECKED, { stage: "connecting" })).toBe(2);
    expect(nowOf(DONE, no("phone_off"), CHECKED, CHECKED)).toBe(3);
    // what is left to do in the phone's Inbox waits while others are sent, and is the last of them after that
    expect(nowOf(INBOX, SENDING, CHECKED)).toBe(2);
    expect(nowOf(INBOX, INBOX, DONE)).toBe(2);
  });

  it("is the only file, however it stands, and none once all of several have ended", () => {
    for (const stage of [CHECKED, SENDING, DONE, CANCELLED, no("no_room")]) expect(nowOf(stage)).toBe(1);
    expect(nowOf(DONE, no("no_room"), CANCELLED)).toBeNull();
    expect(nowOf()).toBeNull();
  });
});

describe("the groups", () => {
  it("keep the order files were added in, the done ones the newest first", () => {
    const s = sorted(queue(DONE, no("no_room"), SENDING, CHECKED, DONE, CANCELLED, CHECKED, INBOX));
    expect(s.now?.id).toBe(3);
    expect(ids(s.notSent)).toEqual([2, 6]);
    expect(ids(s.waiting)).toEqual([4, 7]);
    expect(ids(s.done)).toEqual([8, 5, 1]);
  });

  it("change no order as files go through them, and lose none", () => {
    const n = 15;
    const stages: Stage[] = Array.from({ length: n }, () => CHECKED);
    const ways: Stage[] = [DONE, no("declined"), { stage: "sent", ask: null, late: false }];
    for (let k = 0; k < n; k++) {
      for (const stage of [SENDING, TURN, ways[k % ways.length] ?? DONE]) {
        stages[k] = stage;
        const s = sorted(queue(...stages));
        const all = [...(s.now ? [s.now] : []), ...s.notSent, ...s.waiting, ...s.done];
        expect(ids(all).sort((a, b) => a - b)).toEqual(Array.from({ length: n }, (_, i) => i + 1));
        expect(ids(s.notSent)).toEqual(ids(s.notSent).sort((a, b) => a - b));
        expect(ids(s.waiting)).toEqual(ids(s.waiting).sort((a, b) => a - b));
        expect(ids(s.done)).toEqual(ids(s.done).sort((a, b) => b - a));
      }
    }
  });
});

describe("a row of the list", () => {
  it("says of a file on the phone where it is, or what is left to do there", () => {
    const at = (stage: Stage, i = APP) => rowSays({ ...i, stage });
    expect(at({ stage: "installed", words: "Bomber 2: in Menu" })).toEqual({
      tone: "good",
      lead: "Installed in Menu",
      placed: true,
    });
    expect(at(DONE)).toEqual({ tone: "good", lead: "Installed", placed: false });
    expect(at(INBOX)).toEqual({
      tone: "good",
      lead: "Sent",
      more: "On the phone: At “1 new message”, press Show, then answer its questions.",
    });
    expect(at({ ...INBOX, late: true })).toEqual({
      tone: "warn",
      lead: "Sent",
      more: "The phone doesn't list it yet. To install it, open the message in the phone's Inbox.",
    });
    expect(at({ stage: "sent", ask: null, late: false }, PICTURE)).toEqual({ tone: "good", lead: "Sent" });
  });

  it("has its hint in the row above where that is the same, but for a file that failed", () => {
    const SENT: Stage = { stage: "sent", ask: null, late: false };
    const after = (id: number, words: string, stage: Stage = SENT, i = PICTURE): ItemView => ({
      ...i,
      id,
      routes: [{ via: "infrared", words: "", before: [], after: words === "" ? [] : [words] }],
      stage,
    });
    const above = (items: ItemView[], over: ItemView | null = null) => [...hintsAbove(items, over)];
    const SAVE = "Press Show; its Options save it";
    const CARD = "Press Show, then save the card";
    const seventeen = Array.from({ length: 17 }, (_, k) => after(17 - k, SAVE));
    // of one kind: the newest alone, and once that is removed the next one
    expect(above(seventeen)).toEqual(Array.from({ length: 16 }, (_, k) => 16 - k));
    expect(above(seventeen.slice(1))).toEqual(Array.from({ length: 15 }, (_, k) => 15 - k));
    // another hint is said, and so is the first one again after it, or after a row without any
    expect(
      above([after(6, SAVE), after(5, CARD), after(4, CARD), after(3, SAVE), after(2, ""), after(1, SAVE)]),
    ).toEqual([4]);
    // the file over the list says its own just before the first row
    const app = (id: number) => after(id, "Press Show, then answer its questions", INBOX, APP);
    expect(above([app(2), app(1)], app(3))).toEqual([2, 1]);
    expect(above([app(2), app(1)], after(3, "", SENDING))).toEqual([1]);
    // each that failed says why and what helps
    expect(above([after(2, "", no("declined")), after(1, "", no("declined"))])).toEqual([]);
  });

  it("says why a file did not go and what helps, and of a waiting one only what its heading doesn't", () => {
    expect(rowSays({ ...PICTURE, stage: no("declined") })).toEqual({
      tone: "bad",
      why: "Not accepted on the phone.",
      more: "Send it again, and accept it on the phone.",
    });
    const kept = "p.gif is still on the phone, cut short: delete it in Phone content";
    expect(rowSays({ ...PICTURE, stage: { stage: "cancelled", words: kept } })).toMatchObject({
      lead: "Cancelled",
      more: kept,
    });
    expect(rowSays(APP)).toEqual({ tone: "quiet" });
    // on its other link at the same time
    expect(rowSays({ ...APP, stage: SENDING })).toEqual({ tone: "quiet", lead: "Sending 50 %" });
  });

  it("has its kind and size, or the way it takes with its size", () => {
    expect(itemFacts(APP)).toEqual(["Symbian app", "148 KB"]);
    expect(itemFacts(APP, "over the cable")).toEqual(["148 KB", "over the cable"]);
    // a card written into Contacts sends no file
    expect(itemFacts({ ...APP, bytes: 0 }, "over the cable")).toEqual(["Symbian app", "over the cable"]);
  });

  it("knows the files' own names where the item is called otherwise, and the symbol of its kind", () => {
    expect(ownNames(APP)).toBe("Bomber.sis");
    expect(ownNames(PICTURE)).toBeNull();
    const pair = { ...APP, files: ["Game.jad", "Game.jar"], title: "Game" };
    expect(ownNames(pair)).toBe("Game.jad, Game.jar");
    expect([APP, PICTURE, pair].map(symbolOf)).toEqual(["sis", "jpeg", "jar"]);
    expect(symbolOf({ ...APP, files: ["README"] })).toBe("unknown");
  });
});

describe("taking a file back", () => {
  it("takes one that only waited off the list, and cancels one that has begun", () => {
    expect(cancelCmds(APP)).toEqual([
      { op: "remove", item: 1 },
      { op: "cancel", item: 1 },
    ]);
    for (const stage of [SENDING, TURN, { stage: "connecting" } as const])
      expect(cancelCmds({ ...APP, stage })).toEqual([{ op: "cancel", item: 1 }]);
  });

  it("is sent again only where that can help", () => {
    const helps = (stage: Stage, routes = APP.routes) => againHelps({ ...APP, stage, routes });
    const whys: Why[] = ["phone_off", "no_answer", "unnoticed", "no_room", "installer_open", "declined", "wrong_code"];
    for (const why of [...whys, "stopped", "other"] as const) expect(helps(no(why)), why).toBe(true);
    expect(helps(CANCELLED)).toBe(true);
    expect(helps(no("not_taken"))).toBe(false);
    expect(helps(no("not_taken"), [])).toBe(false);
    // another way may take it
    expect(helps(no("not_taken"), [...APP.routes, ...APP.routes])).toBe(true);
  });
});

describe("a screen reader", () => {
  it("is told how many files were added, and how each ended", () => {
    expect([addedWords(1), addedWords(15)]).toEqual(["1 file added", "15 files added"]);
    const ended = queue({ stage: "installed", words: "Bomber 2: in Menu" }, no("declined"));
    expect(endedWords(ended)).toBe(
      "Bomber 2: Installed in Menu. Bomber 2: Not accepted on the phone. Send it again, and accept it on the phone.",
    );
    expect(endedWords(queue(CANCELLED, CANCELLED))).toBe("2 files cancelled");
  });
});
