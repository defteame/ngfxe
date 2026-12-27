// SPDX-License-Identifier: MPL-2.0
// The card beside the phone (`./InstallPanel.tsx`). Send by: the ways the phone takes content by, chosen before anything
// is sent and kept with the phone; the queue told before each install; infrared's step on the phone said in the head; an
// item whose kind the way does not take said so on its row. The groups: the file at work over them, each file in the
// one it belongs to and in its order, what each row says and opens. What takes a file back, and what is sent again.
// What it scrolls to and where the keyboard goes is `queueSight.test.tsx`'s.

import { act, cleanup, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ContentView, ItemView, ReceivedFile, SendWay, Via } from "@ngfxe/core";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { renderIn, running, started } from "../../../test/harness";
import { stageWords } from "../../../model/content/says";
import { EACH_OWN, firstWords, otherWayWords, sendVia } from "../../../store/content";
import { InstallPanel } from "./InstallPanel";

const WAYS: SendWay[] = [
  { via: "cable", before: [] },
  { via: "infrared", before: ["Turn on infrared: Menu › Connectivity › Infrared"] },
];

/** A card of a kind the cable alone takes, queued by it. */
const CARD: ItemView = {
  id: 1,
  files: ["a.vcf"],
  title: "a.vcf",
  kind: "a business card",
  bytes: 120,
  routes: [{ via: "cable", words: "Contacts (cable)", before: [], after: [] }],
  route: 0,
  stage: { stage: "checked" },
  warnings: [],
};

/** The panel open over the demo phone running, its face offering `ways`, the queue `view`. */
async function panel(ways: SendWay[], view: ContentView | null = null, at: "column" | "band" | "low" = "column") {
  const h = await started({ tickMs: 20, still: true });
  await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
  await running(h);
  const queue = vi.fn();
  h.core.queue = queue;
  act(() => {
    const p = h.store.getState().phone;
    if (p) h.store.setState({ phone: { ...p, face: { ...p.face, send_ways: ways } } });
    h.store.setState({ content: { ...h.store.getState().content, available: true, view, open: true } });
  });
  renderIn(
    h,
    <TooltipProvider>
      <InstallPanel at={at} />
    </TooltipProvider>,
  );
  /** The queue as the core sends it next. */
  const show = (...items: ItemView[]) => {
    act(() => {
      const next: ContentView = { phone: "Demo Phone", items };
      h.store.setState({ content: { ...h.store.getState().content, view: next } });
    });
  };
  return { h, queue, show };
}

const queueOf = (...items: ItemView[]): ContentView => ({ phone: "Demo Phone", items });
const rowOf = (name: string) => screen.getByRole("listitem", { name });
const row = (name: string) => within(rowOf(name));
/** A row's button that shows the rest of it. */
const opener = (name: string) => row(name).getByRole("button", { expanded: false });
/** A row's buttons but that one, by their names. */
const buttons = (name: string) =>
  row(name)
    .getAllByRole("button")
    .filter((b) => !b.hasAttribute("aria-expanded"))
    .map((b) => b.getAttribute("aria-label") ?? b.textContent.trim());
/** The items' numbers: the one over the list, then each group's. */
const groups = () => {
  const ids = (el: Element | null) =>
    [...(el?.querySelectorAll("[data-item]") ?? [])].map((li) => Number(li.getAttribute("data-item")));
  const all = [...document.querySelectorAll("[data-group]")].map((g) => [g.getAttribute("data-group"), ids(g)]);
  return {
    now: ids(document.querySelector("[data-queue-now]")),
    ...(Object.fromEntries(all) as Record<string, number[]>),
  };
};
/** A group's heading, with its button. */
const headOf = (group: string) => {
  const head = screen.getByRole("region", { name: group }).querySelector<HTMLElement>("[data-queue-head]");
  if (head === null) throw new Error(`no heading over ${group}`);
  return head;
};

describe("Send by", () => {
  it("is offered where the phone takes content by more than one way, each kind its own first until one is chosen", async () => {
    const { h, queue } = await panel(WAYS);
    const box = screen.getByLabelText<HTMLSelectElement>("Send by");
    expect([...box.options].map((o) => o.textContent)).toEqual([EACH_OWN, "Cable", "Infrared"]);
    expect(box.value).toBe("");
    // infrared chosen: kept with the phone, the queue told, the step on the phone said before anything is sent
    const remember = vi.spyOn(h.core, "remember");
    fireEvent.change(box, { target: { value: "infrared" } });
    expect(h.store.getState().phone?.options.send_by).toBe("infrared");
    expect(remember).toHaveBeenCalledWith(
      h.store.getState().phone?.key,
      expect.objectContaining({ send_by: "infrared" }),
    );
    expect(queue).toHaveBeenLastCalledWith({ op: "prefer", via: "infrared" });
    const head = screen.getByRole("complementary", { name: "Install queue" });
    expect(within(head).getByText(/^First, turn on infrared: Menu/)).toBeInTheDocument();
    // a line never begins with a menu's arrow
    expect(firstWords(WAYS[1]?.before ?? [])).toBe("First, turn on infrared: Menu\u00a0› Connectivity\u00a0› Infrared");
    // back to each kind's own: nothing kept, no step
    fireEvent.change(box, { target: { value: "" } });
    expect(h.store.getState().phone?.options.send_by).toBe("");
    expect(queue).toHaveBeenLastCalledWith({ op: "prefer", via: null });
    expect(within(head).queryByText(/^First, /)).toBeNull();
  });

  it("is not offered where the phone takes content one way, or its ways are not known", async () => {
    await panel([{ via: "cable", before: [] }]);
    expect(screen.queryByLabelText("Send by")).toBeNull();
    document.body.innerHTML = "";
    await panel([]);
    expect(screen.queryByLabelText("Send by")).toBeNull();
  });

  it("offers Bluetooth beside the FBUS cable", async () => {
    const { queue } = await panel([...WAYS, { via: "bluetooth", before: ["Turn on Bluetooth"] }]);
    const box = screen.getByLabelText<HTMLSelectElement>("Send by");
    expect([...box.options].map((o) => o.textContent)).toEqual([EACH_OWN, "Cable", "Infrared", "Bluetooth"]);
    fireEvent.change(box, { target: { value: "bluetooth" } });
    expect(queue).toHaveBeenLastCalledWith({ op: "prefer", via: "bluetooth" });
  });

  it("says what a way does not take before a file is there, and an app's row the same while it goes", async () => {
    const STEP = "Turn on Bluetooth: Menu › Bluetooth";
    const others = ["Java apps and recordings go over the cable."];
    const { show } = await panel([...WAYS, { via: "bluetooth", before: [STEP], others }]);
    expect(screen.queryByText(others[0] ?? "")).toBeNull();
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "bluetooth" } });
    expect(screen.getByText(others[0] ?? "")).toBeInTheDocument();
    expect(screen.getByText(/^First, turn on Bluetooth: Menu/)).toBeInTheDocument();
    // the app goes over the cable: it says so in each state, and nobody is sent to the phone's Bluetooth
    const app: ItemView = { ...CARD, files: ["Demo.jar"], title: "Demo", kind: "a Java app (MIDlet suite)" };
    const stages: ItemView["stage"][] = [
      { stage: "checked" },
      { stage: "sending", done: 40, total: 120 },
      { stage: "installed", words: "" },
    ];
    for (const stage of stages) {
      show({ ...app, stage });
      const there = stage.stage === "installed";
      expect(screen.queryByText("Java apps are installed over the cable.") === null).toBe(there);
      expect(screen.queryByText(others[0] ?? "")).toBeNull();
      expect(screen.queryByText(/^First, /) === null).toBe(!there);
    }
    // a picture beside it does go by Bluetooth
    const routes: ItemView["routes"] = [{ via: "bluetooth", words: "Gallery (Bluetooth)", before: [STEP], after: [] }];
    show({ ...app, stage: { stage: "sending", done: 40, total: 120 } }, { ...CARD, id: 9, title: "Lake.jpg", routes });
    expect(screen.getByText(/^First, turn on Bluetooth: Menu/)).toBeInTheDocument();
    expect(screen.getAllByText("Java apps are installed over the cable.")).toHaveLength(1);
  });

  it("asks for no step once the link is on in the phone, and again when it is off", async () => {
    const STEP = "Turn on Bluetooth: Menu › Bluetooth";
    const { h } = await panel([...WAYS, { via: "bluetooth", before: [STEP] }]);
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "bluetooth" } });
    const told = (on: Via[] | undefined, items: ItemView[] = []) => {
      act(() => {
        const view: ContentView = { phone: "Demo Phone", items, ...(on ? { on } : {}) };
        h.store.setState({ content: { ...h.store.getState().content, view } });
      });
      return screen.queryByText(/^First, turn on Bluetooth: Menu/) !== null;
    };
    const routes: ItemView["routes"] = [{ via: "bluetooth", words: "", before: [STEP], after: [] }];
    const sent: ItemView = { ...CARD, routes, stage: { stage: "sent", ask: null, late: false } };
    expect(told(undefined)).toBe(true);
    // its infrared is another link
    expect(told(["infrared"])).toBe(true);
    expect(told(["bluetooth"])).toBe(false);
    expect(told(["bluetooth"], [sent])).toBe(false);
    expect(told(["bluetooth"], [sent, { ...sent, id: 9, stage: { stage: "checked" } }])).toBe(false);
    expect(told(undefined, [sent])).toBe(true);
  });

  it("asks for the way's step once: in the head, or on the row of the file that waits for it", async () => {
    const STEP = "Turn on Bluetooth: Menu › Bluetooth";
    const { show } = await panel([...WAYS, { via: "bluetooth", before: [STEP] }]);
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "bluetooth" } });
    const routes: ItemView["routes"] = [{ via: "bluetooth", words: "", before: [STEP], after: [] }];
    const file = (id: number, stage: ItemView["stage"]): ItemView => ({ ...CARD, id, routes, stage });
    const waits = file(1, { stage: "waiting_link", words: STEP, step: true });
    const said = (...items: ItemView[]) => {
      show(...items);
      return screen.queryAllByText(/turn on Bluetooth: Menu/i).map((e) => e.closest("[data-item]") !== null);
    };
    // before anything is sent, and while a file has not come to it: the head's
    expect(said()).toEqual([false]);
    expect(said(file(1, { stage: "checked" }))).toEqual([false]);
    // the file at the step: its row's alone, whatever waits behind it
    expect(said(waits)).toEqual([true]);
    expect(said(waits, file(2, { stage: "checked" }))).toEqual([true]);
    // nothing left to go: the head's again, for the next file
    expect(said(file(1, { stage: "sent", ask: null, late: false }))).toEqual([false]);
    // a file that waits for another way's step says nothing of the chosen one
    const other = file(3, { stage: "waiting_link", words: "Turn on infrared", step: true });
    other.routes = [{ via: "infrared", words: "", before: ["Turn on infrared"], after: [] }];
    expect(said(other, file(2, { stage: "checked" }))).toEqual([false]);
  });

  it("is not offered where the phone has only USB or Bluetooth: it goes by the first that comes up, which its open row says", async () => {
    const words = "Gallery › Images, over the USB cable";
    const { h, queue } = await panel(
      [
        { via: "usb", before: [] },
        { via: "bluetooth", before: [] },
      ],
      { phone: "Demo Phone", items: [{ ...CARD, routes: [{ via: "usb", words, before: [], after: [] }] }] },
    );
    expect(screen.queryByRole("combobox")).toBeNull();
    fireEvent.click(opener("a.vcf"));
    expect(screen.getByText(`Goes to ${words}`)).toBeInTheDocument();
    // a way kept from before is none of its own
    h.core.install = vi.fn();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, send_by: "bluetooth" } } });
      h.store.getState().installFiles([new File(["x"], "a.jar")]);
    });
    expect(queue).toHaveBeenLastCalledWith({ op: "prefer", via: null });
  });

  it("tells the queue the way before each install", async () => {
    const { h, queue } = await panel(WAYS);
    h.core.install = vi.fn();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, send_by: "infrared" } } });
      h.store.getState().installFiles([new File(["x"], "a.jar")]);
    });
    expect(queue).toHaveBeenLastCalledWith({ op: "prefer", via: "infrared" });
    expect(h.core.install).toHaveBeenCalledOnce();
  });

  it("says on an item's row that the way chosen does not take its kind, and the way it goes by", async () => {
    await panel(WAYS, { phone: "Demo Phone", items: [CARD] });
    // each kind's own first way: its row says which
    expect(row("a.vcf").getByText("120 B · over the cable")).toBeInTheDocument();
    expect(screen.queryByText("Business cards go over the cable.")).toBeNull();
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "infrared" } });
    expect(screen.getByText("Business cards go over the cable.")).toBeInTheDocument();
    // the queue's own words for a kind, one of it
    for (const [kind, words] of [
      ["a calendar entry (vCalendar)", "Calendar entries go over the cable."],
      ["an AMR recording", "AMR recordings go over the cable."],
      ["a MIDI tone", "MIDI tones go over the cable."],
    ] as const)
      expect(otherWayWords({ ...CARD, kind }, "infrared")).toBe(words);
    // a program is installed over its way; one put into a folder only goes there
    const game: ItemView = { ...CARD, files: ["Game.jar"], title: "Game", kind: "a Java app (MIDlet suite)" };
    const kept = game.routes.map((r) => ({ ...r, kept: true }));
    expect(otherWayWords(game, "infrared")).toBe("Java apps are installed over the cable.");
    expect(otherWayWords({ ...game, routes: kept }, "infrared")).toBe("Java apps go over the cable.");
    expect(otherWayWords(CARD, "cable")).toBeNull();
    expect(otherWayWords(CARD, null)).toBeNull();
    expect(sendVia("infrared", WAYS)).toBe("infrared");
    expect(sendVia("", WAYS)).toBeNull();
    expect(sendVia("infrared", [{ via: "cable", before: [] }])).toBeNull();
  });
});

/** A song being sent over the cable, a picture waiting its turn, a tone installed. */
const SONG: ItemView = {
  ...CARD,
  id: 1,
  files: ["03 Gutter Vibrations.mp3"],
  title: "03 Gutter Vibrations.mp3",
  kind: "a music file",
  bytes: 6_600_000,
  routes: [{ via: "cable", words: "Gallery › Music files (cable)", before: [], after: [] }],
  stage: { stage: "sending", done: 221_000, total: 6_600_000 },
};
const PICTURE: ItemView = { ...SONG, id: 2, files: ["p.gif"], title: "p.gif", stage: { stage: "checked" } };
const TONE: ItemView = { ...SONG, id: 3, files: ["t.mid"], title: "t.mid", stage: { stage: "installed", words: "" } };

describe("taking a file back", () => {
  it("is a × on each one waiting or being sent; one that only waited leaves the list, one begun is cancelled", async () => {
    const { queue } = await panel(WAYS, queueOf(SONG, PICTURE, TONE));
    expect(buttons(SONG.title)).toEqual([`Cancel ${SONG.title}`]);
    expect(buttons(PICTURE.title)).toEqual(["Cancel p.gif"]);
    expect(buttons(TONE.title)).toEqual(["Remove t.mid"]);
    fireEvent.click(screen.getByRole("button", { name: `Cancel ${SONG.title}` }));
    expect(queue.mock.calls).toEqual([[{ op: "cancel", item: 1 }]]);
    queue.mockClear();
    // should its turn have come meanwhile, the first does nothing and the second cancels it
    fireEvent.click(screen.getByRole("button", { name: "Cancel p.gif" }));
    expect(queue.mock.calls).toEqual([[{ op: "remove", item: 2 }], [{ op: "cancel", item: 2 }]]);
  });

  it("has Cancel all for those under Waiting, the file over the list left alone, and Clear for the other groups", async () => {
    const other: ItemView = { ...PICTURE, id: 5, title: "Other.jar", stage: { stage: "sending", done: 1, total: 4 } };
    const failed: ItemView = {
      ...PICTURE,
      id: 6,
      title: "f.gif",
      stage: { stage: "refused", by: "phone", why: "declined", words: "", left: false },
    };
    const { queue } = await panel(WAYS, queueOf(SONG, PICTURE, TONE, { ...PICTURE, id: 4 }, other, failed));
    const { now } = groups();
    expect(now).toEqual([1]);
    fireEvent.click(within(headOf("Waiting")).getByRole("button", { name: "Cancel all" }));
    expect(queue.mock.calls.map(([c]) => c as unknown)).toEqual([
      { op: "remove", item: 2 },
      { op: "cancel", item: 2 },
      { op: "remove", item: 4 },
      { op: "cancel", item: 4 },
      // another link's, on its way already
      { op: "cancel", item: 5 },
    ]);
    queue.mockClear();
    fireEvent.click(within(headOf("Done")).getByRole("button", { name: "Clear: Done" }));
    expect(queue.mock.calls).toEqual([[{ op: "remove", item: 3 }]]);
    queue.mockClear();
    fireEvent.click(within(headOf("Not sent")).getByRole("button", { name: "Clear: Not sent" }));
    expect(queue.mock.calls).toEqual([[{ op: "remove", item: 6 }]]);
  });

  it("says a cancel under way and what the phone keeps, and has no Cancel all with nothing waiting", async () => {
    const cancelling: ItemView = { ...SONG, stage: { stage: "cancelling" } };
    const kept: ItemView = {
      ...PICTURE,
      stage: { stage: "cancelled", words: "p.gif is still on the phone, cut short: delete it in Phone content" },
    };
    await panel(WAYS, queueOf(cancelling, kept, TONE));
    expect(row(SONG.title).getByRole("status")).toHaveTextContent("Cancelling…");
    expect(row(SONG.title).queryByRole("button", { name: /^Cancel/ })).toBeNull();
    expect(rowOf("p.gif")).toHaveTextContent(
      /Cancelled.*p\.gif is still on the phone, cut short: delete it in Phone content/,
    );
    expect(buttons("p.gif")).toEqual(["Send again: p.gif", "Remove p.gif"]);
    expect(screen.queryByRole("button", { name: "Cancel all" })).toBeNull();
    expect(stageWords({ ...SONG, stage: { stage: "cancelled", words: "" } })).toBe("Cancelled");
  });
});

describe("a file on its way", () => {
  const APP: ItemView = {
    ...CARD,
    files: ["Bomber.sis"],
    title: "Bomber 2",
    kind: "a Symbian app",
    bytes: 148_230,
    routes: [{ via: "cable", words: "", before: [], after: [] }],
  };
  const ONE: SendWay[] = [{ via: "cable", before: [] }];

  it("sets the person's step on the phone apart, with its × alone, and no way to choose nor a group", async () => {
    const step = "Answer its questions to install it.";
    await panel(ONE, queueOf({ ...APP, stage: { stage: "waiting_phone", words: "", ask: { what: "install" } } }));
    const box = screen.getByText(step).closest("[data-phone-step]");
    expect(box).toHaveTextContent("On the phone");
    expect(screen.queryByLabelText("Send by")).toBeNull();
    expect(row("Bomber 2").getByText("Symbian app · 148 KB")).toBeInTheDocument();
    // one file: nothing for several, and no list
    expect(buttons("Bomber 2")).toEqual(["Cancel Bomber 2"]);
    expect(groups()).toEqual({ now: [1] });
    expect(document.querySelector("[data-install-list]")).toBeNull();
    // the file's own name, where the program is called otherwise
    expect(screen.queryByText("Bomber.sis")).toBeNull();
    fireEvent.click(opener("Bomber 2"));
    expect(screen.getByText("Bomber.sis")).toBeInTheDocument();
  });

  it("asks about a taken name, and gives the answer", async () => {
    const taken = queueOf({ ...APP, stage: { stage: "name_taken", name: "Bomber.sis" } });
    for (const [name, replace] of [
      ["Replace", true],
      ["Keep both", false],
    ] as const) {
      const { queue } = await panel(ONE, taken);
      expect(screen.getByRole("status")).toHaveTextContent("The phone already has a file named Bomber.sis");
      fireEvent.click(screen.getByRole("button", { name }));
      expect(queue).toHaveBeenLastCalledWith({ op: "name", item: 1, replace });
      cleanup();
    }
  });
});

describe("the groups", () => {
  const file = (id: number, name: string, stage: ItemView["stage"]): ItemView => ({
    ...CARD,
    id,
    files: [name],
    title: name,
    kind: "a picture",
    stage,
  });
  const CHECKED: ItemView["stage"] = { stage: "checked" };
  const SENDING: ItemView["stage"] = { stage: "sending", done: 1, total: 4 };
  const SENT: ItemView["stage"] = { stage: "sent", ask: null, late: false };
  const DECLINED: ItemView["stage"] = {
    stage: "refused",
    by: "link",
    why: "declined",
    words: "pushing d.gif over Bluetooth: the connection was not accepted on the phone",
    left: false,
  };

  it("have each its files in the order they were added, counted, and none is there without a file", async () => {
    const items = Array.from({ length: 6 }, (_, i) => file(i + 1, `${String(i + 1)}.gif`, CHECKED));
    const { show } = await panel(WAYS, queueOf(...items));
    expect(groups()).toEqual({ now: [1], Waiting: [2, 3, 4, 5, 6] });
    expect(headOf("Waiting")).toHaveTextContent(/^Waiting5/);
    const at = (...stages: ItemView["stage"][]) => {
      show(...items.map((i, k) => ({ ...i, stage: stages[k] ?? CHECKED })));
      return groups();
    };
    expect(at(SENT, SENDING)).toEqual({ now: [2], Waiting: [3, 4, 5, 6], Done: [1] });
    expect(at(SENT, DECLINED, SENDING)).toEqual({ now: [3], "Not sent": [2], Waiting: [4, 5, 6], Done: [1] });
    expect(at(SENT, DECLINED, SENT, DECLINED, SENT, SENT)).toEqual({ now: [], "Not sent": [2, 4], Done: [6, 5, 3, 1] });
    // they stand in that order down the list
    expect([...document.querySelectorAll("[data-group]")].map((g) => g.getAttribute("data-group"))).toEqual([
      "Not sent",
      "Done",
    ]);
  });

  it("say what is left to do on the phone once for files of a kind, and to a screen reader for each", async () => {
    const SAVE = "Press Show; its Options save it";
    const CARD = "Press Show, then save the card";
    const sent = (id: number, name: string, after: string, stage: ItemView["stage"] = SENT): ItemView => ({
      ...file(id, name, stage),
      routes: [{ via: "infrared", words: "Messaging › Inbox", before: [], after: [after] }],
    });
    const all = [
      sent(1, "1.gif", SAVE),
      sent(2, "2.gif", SAVE),
      sent(3, "3.vcf", CARD),
      sent(4, "4.gif", SAVE, DECLINED),
      sent(5, "5.gif", SAVE, DECLINED),
      sent(6, "6.gif", SAVE),
      sent(7, "7.gif", SAVE),
      sent(8, "8.gif", SAVE),
    ];
    const { show } = await panel(WAYS, queueOf(...all));
    /** The rows whose hint is in sight, down the list. */
    const inSight = () =>
      screen
        .getAllByText(/^On the phone: Press Show|Send it again, and accept it/)
        .filter((p) => !p.classList.contains("sr-only"))
        .map((p) => p.closest("li")?.getAttribute("aria-label"));
    expect(inSight()).toEqual(["4.gif", "5.gif", "8.gif", "3.vcf", "2.gif"]);
    for (const { title } of all.filter((i) => i.stage === SENT)) {
      expect(row(title).getAllByText(/^On the phone: Press Show/)).toHaveLength(1);
    }
    // the newest is removed: the next one shows it
    show(...all.slice(0, -1));
    expect(inSight()).toEqual(["4.gif", "5.gif", "7.gif", "3.vcf", "2.gif"]);
  });

  it("say once what happened to a file that did not go, and what to do", async () => {
    await panel(WAYS, queueOf(file(4, "d.gif", DECLINED)));
    expect(rowOf("d.gif")).toHaveTextContent(/Not accepted on the phone\. Send it again, and accept it on the phone\./);
    expect(rowOf("d.gif")).not.toHaveTextContent(/pushing|connection/);
    expect(buttons("d.gif")).toEqual(["Send again: d.gif", "Remove d.gif"]);
  });

  it("offer to send one again only where that can help", async () => {
    const no = (why: "no_room" | "not_taken"): ItemView["stage"] => ({ ...DECLINED, stage: "refused", why, words: "" });
    const either: ItemView["routes"] = [
      { via: "cable", words: "Gallery (cable)", before: [], after: [] },
      { via: "infrared", words: "Gallery (infrared)", before: [], after: [] },
    ];
    const { queue } = await panel(
      WAYS,
      queueOf(
        file(1, "a.gif", no("no_room")),
        file(2, "b.gif", no("not_taken")),
        { ...file(3, "c.gif", no("not_taken")), routes: either },
        file(4, "d.gif", { stage: "cancelled", words: "" }),
      ),
    );
    expect(groups()).toEqual({ now: [], "Not sent": [1, 2, 3, 4] });
    expect(buttons("a.gif")).toContain("Send again: a.gif");
    expect(buttons("b.gif")).toEqual(["Remove b.gif"]);
    // another way may take it: chosen in its open row
    fireEvent.click(opener("c.gif"));
    fireEvent.change(row("c.gif").getByRole("combobox", { name: "How c.gif goes to the phone" }), {
      target: { value: "1" },
    });
    expect(queue).toHaveBeenLastCalledWith({ op: "route", item: 3, route: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Send again: c.gif" }));
    expect(queue).toHaveBeenLastCalledWith({ op: "retry", item: 3 });
    expect(buttons("d.gif")).toContain("Send again: d.gif");
  });

  it("offer in an open row to send a program again that was only put into a folder, and to install one again", async () => {
    const stage: ItemView["stage"] = { stage: "installed", words: "" };
    const route: ItemView["routes"][number] = { via: "cable", words: "", before: [], after: [] };
    const app: ItemView = { ...TONE, id: 7, files: ["Game.jar"], title: "Game", stage };
    await panel(
      WAYS,
      queueOf({ ...app, routes: [route] }, { ...app, id: 8, title: "Chess", routes: [{ ...route, kept: true }] }),
    );
    expect(row("Game").getByText("Installed")).toBeInTheDocument();
    expect(row("Chess").getByText("Saved")).toBeInTheDocument();
    expect(buttons("Game")).toEqual(["Remove Game"]);
    fireEvent.click(opener("Game"));
    expect(row("Game").getByRole("button", { name: "Install again: Game" })).toBeInTheDocument();
    // one row is open at a time
    fireEvent.click(opener("Chess"));
    expect(row("Chess").getByRole("button", { name: "Send again: Chess" })).toBeInTheDocument();
    expect(row("Game").queryByRole("button", { name: "Install again: Game" })).toBeNull();
  });

  it("close an open row with Escape, and only the row", async () => {
    const { h } = await panel(WAYS, queueOf(SONG, PICTURE, TONE));
    fireEvent.click(opener("t.mid"));
    const again = row("t.mid").getByRole("button", { name: "Send again: t.mid" });
    again.focus();
    fireEvent.keyDown(again, { key: "Escape" });
    expect(screen.queryByRole("button", { name: "Send again: t.mid" })).toBeNull();
    expect(opener("t.mid")).toHaveFocus();
    expect(h.store.getState().content.open).toBe(true);
  });

  it("keep the file over the list in sight, however many wait", async () => {
    const items = Array.from({ length: 15 }, (_, i) =>
      file(i + 1, `${String(i + 1)}.gif`, i === 0 ? SENDING : CHECKED),
    );
    await panel(WAYS, queueOf(...items));
    const now = rowOf("1.gif");
    expect(now.closest("[data-install-list]")).toBeNull();
    expect(now.closest("[data-install-panel]")).not.toBeNull();
    expect(rowOf("15.gif").closest("[data-install-list]")).not.toBeNull();
  });
});

describe("on a phone's window", () => {
  const ONE: SendWay[] = [{ via: "cable", before: [] }];
  const file = (id: number, name: string, stage: ItemView["stage"]): ItemView => ({
    ...CARD,
    id,
    files: [name],
    title: name,
    stage,
  });
  const INBOX: ItemView["stage"] = { stage: "sent", ask: { what: "inbox" }, late: false };

  it("is as tall for every state of a file, for four files, for none and for the phone's own, so the phone keeps its size", async () => {
    const heights = new Set<string>();
    const stages: ItemView["stage"][] = [
      { stage: "checked" },
      { stage: "sending", done: 1, total: 2 },
      { stage: "name_taken", name: "a.jar" },
      INBOX,
      { stage: "refused", by: "phone", why: "no_room", words: "", left: true },
    ];
    const sent: ReceivedFile = {
      id: "received/1",
      name: "a.vcf",
      kind: "vcard",
      kind_by: "magic",
      size: 75,
      stage: { stage: "here" },
    };
    const queues = [
      ...stages.map((stage) => [file(1, "a.jar", stage)]),
      stages.map((s, k) => file(k, `${k}.jar`, s)),
      [],
    ];
    for (const [items, files] of queues.flatMap((q) => [[q, null] as const, [q, []] as const, [q, [sent]] as const])) {
      const { h } = await panel(ONE, { phone: "Demo Phone", items }, "band");
      act(() => {
        const came = files === null ? null : { pc: "ngfxe PC", files: [...files] };
        h.store.setState({ content: { ...h.store.getState().content, came } });
      });
      const card = screen.getByRole("complementary");
      heights.add(card.style.height);
      cleanup();
    }
    expect([...heights]).toEqual(["340px"]);
  });

  it("gives an open row of the list the room of Send by, on an upright one", async () => {
    const { show } = await panel(WAYS, queueOf(SONG, PICTURE, TONE), "band");
    const card = screen.getByRole("complementary");
    expect(card.style.height).toBe("408px");
    fireEvent.click(opener("p.gif"));
    expect(screen.queryByLabelText("Send by")).toBeNull();
    expect(card.style.height).toBe("408px");
    fireEvent.click(row("p.gif").getByRole("button", { expanded: true }));
    expect(screen.getByLabelText("Send by")).toBeInTheDocument();
    // it is back once that row has gone, or is the file at work
    fireEvent.click(opener("p.gif"));
    show(SONG, TONE);
    expect(screen.getByLabelText("Send by")).toBeInTheDocument();
    fireEvent.click(opener(SONG.title));
    expect(screen.getByLabelText("Send by")).toBeInTheDocument();
  });

  it("scrolls as one on a turned one, Send by and the file at work with the list", async () => {
    await panel(WAYS, queueOf(SONG, PICTURE), "low");
    const list = document.querySelector("[data-install-list]");
    expect(list).toContainElement(screen.getByLabelText("Send by"));
    expect(list).toContainElement(rowOf(SONG.title));
    // the same name for a screen reader where the button is short
    expect(screen.getByRole("button", { name: "Add files…" })).toHaveTextContent(/^Add…$/);
  });

  it("keeps the last file sent over the list, so what is still to do with it on the phone is read", async () => {
    const sent = (id: number): ItemView => file(id, `${String(id)}.jar`, INBOX);
    const items = [sent(1), sent(2), file(3, "c.jar", { stage: "installed", words: "" })];
    const { show } = await panel(ONE, queueOf(...items), "band");
    expect(groups()).toEqual({ now: [2], Done: [3, 1] });
    expect(row("2.jar").getByRole("status")).toHaveTextContent(/At “1 new message”, press Show/);
    // the next file at work takes its place
    show(...items, file(4, "d.gif", { stage: "connecting" }));
    expect(groups()).toEqual({ now: [4], Done: [3, 2, 1] });
    expect(rowOf("2.jar")).toHaveTextContent(/On the phone: At “1 new message”, press Show/);
  });
});
