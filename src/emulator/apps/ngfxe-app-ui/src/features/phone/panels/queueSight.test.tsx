// SPDX-License-Identifier: MPL-2.0
// What the card beside the phone shows as files are added, come and go (`./queueSight.ts`): the last one added is
// scrolled into sight and lit, a file from the phone doesn't move the list under a person at work in it, an open row is
// shown whole; what a screen reader is told; and where the keyboard goes as a row leaves. The rows are laid out here by
// hand, one under the other: the browser scenes have the real ones.

import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";

import type { ItemView, ReceivedFile } from "../../../core/types";
import { renderIn, running, started } from "../../../test/harness";
import { InstallPanel } from "./InstallPanel";

const HEAD = 30;
const ROW = 60;
/** The list's own height: a heading and three rows. */
const ROOM = HEAD + 3 * ROW;

const list = () => document.querySelector<HTMLElement>("[data-install-list]");
const lit = () => [...document.querySelectorAll("[data-highlight]")].map((r) => r.getAttribute("aria-label"));

/** A box of the list, laid out by hand: each heading and row under the one before it, an open row twice as tall. */
function boxOf(el: Element): DOMRect {
  const l = list();
  if (!l?.contains(el)) return new DOMRect();
  if (el === l) return new DOMRect(0, 0, 300, ROOM);
  let y = -l.scrollTop;
  for (const part of l.querySelectorAll("[data-queue-head], [data-queue-row]")) {
    const row = part.hasAttribute("data-queue-row");
    const open = part.querySelector('[data-open-row][aria-expanded="true"]') !== null;
    const h = row ? (open ? 2 * ROW : ROW) : HEAD;
    if (part === el) return new DOMRect(0, y, 300, h);
    y += h;
  }
  return new DOMRect();
}

beforeEach(() => {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return boxOf(this);
  });
  vi.spyOn(Element.prototype, "scrollTo").mockImplementation(function (this: Element, to?: unknown) {
    this.scrollTop = (to as ScrollToOptions).top ?? 0;
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const item = (id: number, stage: ItemView["stage"] = { stage: "checked" }): ItemView => ({
  id,
  files: [`${String(id)}.gif`],
  title: `${String(id)}.gif`,
  kind: "a picture",
  bytes: 100,
  routes: [{ via: "usb", words: "Gallery", before: [], after: [] }],
  route: 0,
  stage,
  warnings: [],
});
const SENDING: ItemView["stage"] = { stage: "sending", done: 1, total: 4 };
/** The first of `n` files being sent, the others waiting. */
const queue = (n: number) => Array.from({ length: n }, (_, i) => item(i + 1, i === 0 ? SENDING : undefined));
const came = (n: number): ReceivedFile => ({
  id: `received/${String(n)}`,
  name: `Card ${String(n)}.vcf`,
  kind: "vcard",
  kind_by: "magic",
  size: 75,
  stage: { stage: "here" },
});

/** The card over the running demo phone: `gives` is the queue as the core sends it, with the items it has added. */
async function card() {
  const h = await started({ tickMs: 20, still: true });
  await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
  await running(h);
  h.core.queue = vi.fn();
  h.core.clearReceived = vi.fn();
  renderIn(
    h,
    <TooltipProvider>
      <InstallPanel />
    </TooltipProvider>,
  );
  const gives = (items: ItemView[], added?: number[]) => {
    act(() => {
      const { content } = h.store.getState();
      const view = { phone: "Demo Phone", items };
      const more = added === undefined ? {} : { added: new Set(added) };
      h.store.setState({ content: { ...content, available: true, open: true, view, ...more } });
    });
  };
  const sends = (...files: ReceivedFile[]) => {
    act(() => {
      const { content } = h.store.getState();
      const had = new Set(content.came?.files.map((f) => f.id));
      const arrived = new Set(files.map((f) => f.id).filter((id) => !had.has(id)));
      const more = arrived.size > 0 ? { arrived } : {};
      h.store.setState({ content: { ...content, open: true, came: { pc: "ngfxe PC", files }, ...more } });
    });
  };
  return { h, gives, sends };
}

/** Whether a row is whole inside the list's room. */
const inSight = (name: string) => {
  const r = boxOf(screen.getByRole("listitem", { name }));
  return r.top >= 0 && r.bottom <= ROOM;
};

describe("files added", () => {
  it("are scrolled into sight and lit for a moment where others were there; the first ones are neither", async () => {
    const { gives } = await card();
    const fifteen = queue(15);
    gives(
      fifteen,
      fifteen.map((i) => i.id),
    );
    expect(list()?.scrollTop).toBe(0);
    expect(lit()).toEqual([]);
    const all = [...fifteen, item(16), item(17)];
    gives(all, [16, 17]);
    expect(inSight("17.gif")).toBe(true);
    expect(inSight("2.gif")).toBe(false);
    expect(lit()).toEqual(["16.gif", "17.gif"]);
    // the row at work stays over the list
    expect(screen.getByRole("listitem", { name: "1.gif" }).closest("[data-install-list]")).toBeNull();
    // progress moves nothing
    const at = list()?.scrollTop;
    gives([item(1, { stage: "sending", done: 3, total: 4 }), ...all.slice(1)]);
    expect(list()?.scrollTop).toBe(at);
    await waitFor(() => {
      expect(lit()).toEqual([]);
    });
    // even where the person had moved the list
    act(() => {
      fireEvent.wheel(list() ?? document.body);
      list()?.scrollTo({ top: 0 });
    });
    gives([...all, item(18)], [18]);
    expect(inSight("18.gif")).toBe(true);
  });

  it("are told to a screen reader, and how each ended", async () => {
    const { gives } = await card();
    const said = () => document.querySelector("[data-queue-said]")?.textContent;
    gives(queue(3), [1, 2, 3]);
    await waitFor(() => {
      expect(said()).toBe("3 files added");
    });
    gives([item(1, { stage: "sent", ask: null, late: false }), item(2, SENDING), item(3)]);
    await waitFor(() => {
      expect(said()).toBe("1.gif: Sent.");
    });
    gives([item(1, { stage: "sent", ask: null, late: false }), item(2, SENDING)]);
    await waitFor(() => {
      expect(said()).toBe("1 file cancelled");
    });
  });

  it("are told no more once the card has gone", async () => {
    const { gives } = await card();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    gives(queue(3), [1, 2, 3]);
    expect(vi.getTimerCount()).toBe(1);
    cleanup();
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("a file from the phone", () => {
  it("is scrolled into sight, unless its person is at work in the list", async () => {
    const { gives, sends } = await card();
    gives(queue(15), [1]);
    list()?.scrollTo({ top: 200 });
    sends(came(1));
    expect(inSight("Card 1.vcf")).toBe(true);
    expect(lit()).toEqual(["Card 1.vcf"]);
    const away = () => {
      list()?.scrollTo({ top: 400 });
    };
    // the pointer over the list
    away();
    fireEvent.pointerEnter(list() ?? document.body, { pointerType: "mouse" });
    sends(came(1), came(2));
    expect(list()?.scrollTop).toBe(400);
    expect(lit()).toEqual(["Card 2.vcf"]);
    // moved there by its person's finger
    fireEvent.pointerLeave(list() ?? document.body);
    fireEvent.touchMove(list() ?? document.body);
    sends(came(1), came(2), came(3));
    expect(list()?.scrollTop).toBe(400);
    expect(within(screen.getByRole("region", { name: "Received from the phone" })).getByText("3")).toBeInTheDocument();
    // back at its top, it shows what comes
    list()?.scrollTo({ top: 0 });
    sends(came(1), came(2), came(3), came(4));
    expect(inSight("Card 4.vcf")).toBe(true);
  });
});

describe("the list", () => {
  it("shows an opened row whole", async () => {
    const { gives } = await card();
    gives(queue(15), [1]);
    // the last whole in sight: open, it is taller
    const row = screen.getByRole("listitem", { name: "4.gif" });
    expect(inSight("4.gif")).toBe(true);
    fireEvent.click(within(row).getByRole("button", { expanded: false }));
    expect(boxOf(row).height).toBe(2 * ROW);
    expect(inSight("4.gif")).toBe(true);
  });

  it("goes back to its top as the queue ends with a file not sent, and stays put otherwise", async () => {
    const { gives } = await card();
    const done: ItemView["stage"] = { stage: "sent", ask: null, late: false };
    const no: ItemView["stage"] = { stage: "refused", by: "phone", why: "declined", words: "", left: false };
    const five = [item(1, done), item(2, done), item(3, done), item(4, SENDING), item(5)];
    gives(five, [1]);
    list()?.scrollTo({ top: 90 });
    gives([...five.slice(0, 3), item(4, no), item(5, SENDING)]);
    expect(list()?.scrollTop).toBe(90);
    gives([...five.slice(0, 3), item(4, no), item(5, done)]);
    expect(list()?.scrollTop).toBe(0);
  });
});

describe("the keyboard", () => {
  /** A button pressed with Enter: a click by no pointer. */
  const press = (name: string) => {
    const b = screen.getByRole("button", { name });
    b.focus();
    fireEvent.click(b, { detail: 0 });
  };

  it("goes on to the next row as one leaves, to the one before from the last, and to the head from the only one", async () => {
    const { gives } = await card();
    gives(queue(4), [1]);
    press("Cancel 2.gif");
    gives([item(1, SENDING), item(3), item(4)]);
    expect(screen.getByRole("button", { name: "Cancel 3.gif" })).toHaveFocus();
    press("Cancel 4.gif");
    gives([item(1, SENDING), item(3)]);
    expect(screen.getByRole("button", { name: "Cancel 3.gif" })).toHaveFocus();
    press("Cancel all");
    gives([item(1, SENDING)]);
    expect(screen.getByRole("button", { name: "Add files…" })).toHaveFocus();
  });
});
