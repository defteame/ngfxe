// SPDX-License-Identifier: MPL-2.0
// The install queue's Send by (`./InstallPanel.tsx`): the ways the phone takes content by, chosen before anything is
// sent and kept with the phone; the queue told before each install; infrared's step on the phone said in the head; an
// item whose kind the way does not take said so on its card. Cancel: an item waiting or being sent, or all of them, and
// what the phone keeps of a cancelled one said.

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
async function panel(ways: SendWay[], view: ContentView | null = null, band = false) {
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
      <InstallPanel band={band} />
    </TooltipProvider>,
  );
  return { h, queue };
}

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
    const { h } = await panel([...WAYS, { via: "bluetooth", before: [STEP], others }]);
    expect(screen.queryByText(others[0] ?? "")).toBeNull();
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "bluetooth" } });
    expect(screen.getByText(others[0] ?? "")).toBeInTheDocument();
    expect(screen.getByText(/^First, turn on Bluetooth: Menu/)).toBeInTheDocument();
    // the app goes over the cable: it says so in each state, and nobody is sent to the phone's Bluetooth
    const app: ItemView = { ...CARD, files: ["Demo.jar"], title: "Demo", kind: "a Java app (MIDlet suite)" };
    const show = (...items: ItemView[]) => {
      act(() => {
        h.store.setState({ content: { ...h.store.getState().content, view: { phone: "Demo Phone", items } } });
      });
    };
    const stages: ItemView["stage"][] = [
      { stage: "checked" },
      { stage: "sending", done: 40, total: 120 },
      { stage: "installed", words: "" },
    ];
    for (const stage of stages) {
      show({ ...app, stage });
      expect(screen.getByText("Java apps are installed over the cable.")).toBeInTheDocument();
      expect(screen.queryByText(others[0] ?? "")).toBeNull();
      expect(screen.queryByText(/^First, /) === null).toBe(stage.stage !== "installed");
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
    const { h } = await panel([...WAYS, { via: "bluetooth", before: [STEP] }]);
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "bluetooth" } });
    const routes: ItemView["routes"] = [{ via: "bluetooth", words: "", before: [STEP], after: [] }];
    const file = (id: number, stage: ItemView["stage"]): ItemView => ({ ...CARD, id, routes, stage });
    const waits = file(1, { stage: "waiting_link", words: STEP, step: true });
    const said = (...items: ItemView[]) => {
      act(() => {
        const view: ContentView = { phone: "Demo Phone", items };
        h.store.setState({ content: { ...h.store.getState().content, view } });
      });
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

  it("is not offered where the phone has only USB or Bluetooth: it goes by the first that comes up, which its card says", async () => {
    const words = "Gallery › Images, over the USB cable";
    const { h, queue } = await panel(
      [
        { via: "usb", before: [] },
        { via: "bluetooth", before: [] },
      ],
      { phone: "Demo Phone", items: [{ ...CARD, routes: [{ via: "usb", words, before: [], after: [] }] }] },
    );
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(screen.getByText(words)).toBeInTheDocument();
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

  it("says on an item's card that the way chosen does not take its kind, and the way it goes by", async () => {
    await panel(WAYS, { phone: "Demo Phone", items: [CARD] });
    expect(screen.queryByText(/over the cable/)).toBeNull();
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

describe("Cancel", () => {
  /** The song being sent over the cable, a picture waiting its turn, a tone installed. */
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
  const card = (title: string) =>
    within(screen.getByText(title, { selector: "span[title]" }).closest("li") as HTMLElement);

  it("is offered on each item waiting or being sent, and Cancel all on the queue", async () => {
    const { queue } = await panel(WAYS, { phone: "Demo Phone", items: [SONG, PICTURE, TONE] });
    expect(
      card(SONG.title)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Cancel"]);
    expect(
      card(PICTURE.title)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Cancel"]);
    expect(
      card(TONE.title)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Clear", "Send again"]);
    fireEvent.click(card(SONG.title).getByRole("button", { name: "Cancel" }));
    expect(queue).toHaveBeenLastCalledWith({ op: "cancel", item: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Cancel all" }));
    expect(queue).toHaveBeenLastCalledWith({ op: "cancel_all" });
  });

  it("offers to send a program again that was only put into a folder, and to install one again", async () => {
    const stage: ItemView["stage"] = { stage: "installed", words: "" };
    const route: ItemView["routes"][number] = { via: "cable", words: "", before: [], after: [] };
    const app: ItemView = { ...TONE, id: 7, files: ["Game.jar"], title: "Game", stage };
    const items: ItemView[] = [
      { ...app, routes: [route] },
      { ...app, id: 8, title: "Chess", routes: [{ ...route, kept: true }] },
    ];
    await panel(WAYS, { phone: "Demo Phone", items });
    expect(card("Game").getByRole("status")).toHaveTextContent("Installed");
    expect(card("Game").getByRole("button", { name: "Install again" })).toBeInTheDocument();
    expect(card("Chess").getByRole("status")).toHaveTextContent("Saved");
    expect(card("Chess").getByRole("button", { name: "Send again" })).toBeInTheDocument();
  });

  it("says a cancel under way and what the phone keeps; nothing left to cancel, Cancel all is off", async () => {
    const cancelling: ItemView = { ...SONG, stage: { stage: "cancelling" } };
    const kept: ItemView = {
      ...PICTURE,
      stage: { stage: "cancelled", words: "p.gif is still on the phone, cut short: delete it in Phone content" },
    };
    await panel(WAYS, { phone: "Demo Phone", items: [cancelling, kept, TONE] });
    expect(card(SONG.title).getByRole("status")).toHaveTextContent("Cancelling…");
    expect(card(SONG.title).queryAllByRole("button")).toEqual([]);
    expect(card(PICTURE.title).getByRole("status")).toHaveTextContent(
      "Cancelled: p.gif is still on the phone, cut short: delete it in Phone content",
    );
    expect(
      card(PICTURE.title)
        .getAllByRole("button")
        .map((b) => b.textContent.trim()),
    ).toEqual(["Clear", "Send again"]);
    expect(screen.getByRole("button", { name: "Cancel all" })).toBeDisabled();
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

  it("sets the person's step on the phone apart, with Cancel alone, and no way to choose", async () => {
    const step = "Answer its questions to install it.";
    await panel(ONE, {
      phone: "Demo Phone",
      items: [{ ...APP, stage: { stage: "waiting_phone", words: "", ask: { what: "install" } } }],
    });
    const box = screen.getByText(step).closest("[data-phone-step]");
    expect(box).toHaveTextContent("On the phone");
    expect(screen.queryByLabelText("Send by")).toBeNull();
    expect(screen.getByText(/^Bomber\.sis · Symbian app/)).toBeInTheDocument();
    // one file: its own Cancel, and nothing for several
    expect(screen.getAllByRole("button").map((b) => b.textContent.trim())).toEqual(["Add files…", "", "Cancel"]);
  });

  it("asks about a taken name, and gives the answer", async () => {
    const taken: ContentView = {
      phone: "Demo Phone",
      items: [{ ...APP, stage: { stage: "name_taken", name: "Bomber.sis" } }],
    };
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

describe("a file that did not go", () => {
  const picture = (id: number, name: string, stage: ItemView["stage"]): ItemView => ({
    ...CARD,
    id,
    files: [name],
    title: name,
    kind: "a picture",
    stage,
  });
  const SENT: ItemView["stage"] = { stage: "sent", ask: null, late: false };
  const DECLINED: ItemView["stage"] = {
    stage: "refused",
    by: "link",
    why: "declined",
    words: "pushing d.gif over Bluetooth: the connection was not accepted on the phone",
    left: false,
  };
  const items = [
    picture(1, "a.gif", SENT),
    picture(2, "b.gif", SENT),
    picture(3, "c.gif", SENT),
    picture(4, "d.gif", { stage: "sending", done: 1, total: 4 }),
  ];
  const rows = () => [...screen.getByRole("list").children].map((li) => li.getAttribute("data-item"));

  it("stands first in the list, which goes back to its top for it", async () => {
    const { h } = await panel(WAYS, { phone: "Demo Phone", items });
    const show = (next: ItemView[]) => {
      act(() => {
        h.store.setState({ content: { ...h.store.getState().content, view: { phone: "Demo Phone", items: next } } });
      });
    };
    const list = document.querySelector("[data-install-list]");
    if (!list) throw new Error("no list of files");
    expect(rows()).toEqual(["1", "2", "3", "4"]);
    list.scrollTop = 200;
    show(items.map((i) => (i.id === 4 ? { ...i, stage: DECLINED } : i)));
    expect(rows()).toEqual(["4", "1", "2", "3"]);
    expect(list.scrollTop).toBe(0);
    // the person's turn goes before it, and the list stays where they moved it once it is cleared
    show([
      ...items.slice(0, 3),
      { ...picture(4, "d.gif", DECLINED) },
      picture(5, "e.gif", { stage: "name_taken", name: "e.gif" }),
    ]);
    expect(rows()).toEqual(["5", "4", "1", "2", "3"]);
    list.scrollTop = 90;
    show([...items.slice(0, 3), picture(5, "e.gif", { stage: "name_taken", name: "e.gif" })]);
    expect(list.scrollTop).toBe(90);
  });

  it("says once what happened, and what to do", async () => {
    await panel(WAYS, { phone: "Demo Phone", items: [{ ...items[3], stage: DECLINED } as ItemView] });
    const row = screen.getByRole("listitem");
    expect(within(row).getByText("Not accepted on the phone")).toBeInTheDocument();
    expect(within(row).getByText("Send it again, and accept it on the phone.")).toBeInTheDocument();
    expect(row).not.toHaveTextContent(/pushing|connection/);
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
  const rows = () => [...screen.getByRole("list").children].map((li) => li.getAttribute("data-item"));
  /** The open file's number: its row has a state's box, the others are a button each. */
  const open = () => [...document.querySelectorAll("li[data-says]")].map((li) => li.getAttribute("data-item"));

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
      const { h } = await panel(ONE, { phone: "Demo Phone", items }, true);
      act(() => {
        const came = files === null ? null : { pc: "ngfxe PC", files: [...files] };
        h.store.setState({ content: { ...h.store.getState().content, came } });
      });
      const card = screen.getByRole("complementary");
      heights.add(card.style.height);
      cleanup();
    }
    expect([...heights]).toEqual(["332px"]);
  });

  it("opens the file that waits for the person, first, and the others by a press on their line", async () => {
    const view: ContentView = {
      phone: "Demo Phone",
      items: [
        file(1, "a.gif", { stage: "installed", words: "Gallery" }),
        file(2, "b.gif", { stage: "sending", done: 1, total: 4 }),
        file(3, "c.jar", INBOX),
        file(4, "d.gif", { stage: "checked" }),
      ],
    };
    const { h } = await panel(ONE, view, true);
    expect(rows()).toEqual(["3", "1", "2", "4"]);
    expect(open()).toEqual(["3"]);
    expect(screen.getByText("4 files")).toBeInTheDocument();
    expect(screen.getAllByRole("button", { expanded: false }).map((b) => b.textContent)).toEqual([
      "a.gifSaved",
      "b.gifSending 25 %",
      "d.gifWaiting",
    ]);
    fireEvent.click(screen.getByRole("button", { name: /^a\.gif/ }));
    expect(open()).toEqual(["1"]);
    // the next one's turn: it opens by itself
    act(() => {
      const items = view.items.map((i) =>
        i.id === 3 ? { ...i, stage: { stage: "installed", words: "" } as const } : i,
      );
      h.store.setState({ content: { ...h.store.getState().content, view: { ...view, items } } });
    });
    expect(open()).toEqual(["2"]);
  });

  it("keeps the last file sent open, so what is still to do with it on the phone is read", async () => {
    const after = ['The phone says "File received": Show, then Save, and choose a folder'];
    const routes: ItemView["routes"] = [{ via: "bluetooth", words: "", before: [], after }];
    const sent = (id: number): ItemView => ({
      ...file(id, `${id}.jpg`, { stage: "sent", ask: null, late: false }),
      routes,
    });
    const items = [sent(1), sent(2), file(3, "c.jar", { stage: "installed", words: "" })];
    const { h } = await panel(ONE, { phone: "Demo Phone", items }, true);
    expect(open()).toEqual(["2"]);
    expect(screen.getByText(/“File received”: Show, then Save, and choose a folder\.$/)).toBeInTheDocument();
    // the next file at work takes its place
    act(() => {
      const view = { phone: "Demo Phone", items: [...items, file(4, "d.gif", { stage: "connecting" })] };
      h.store.setState({ content: { ...h.store.getState().content, view } });
    });
    expect(open()).toEqual(["4"]);
  });
});
