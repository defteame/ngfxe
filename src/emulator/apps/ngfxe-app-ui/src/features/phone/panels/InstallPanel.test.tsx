// SPDX-License-Identifier: MPL-2.0
// The install queue's Send by (`./InstallPanel.tsx`): the ways the phone takes content by, chosen before anything is
// sent and kept with the phone; the queue told before each install; infrared's step on the phone said in the head; an
// item whose kind the way does not take said so on its card. Cancel: an item waiting or being sent, or all of them, and
// what the phone keeps of a cancelled one said.

import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ContentView, ItemView, SendWay } from "@ngfxe/core";
import { renderIn, running, started } from "../../../test/harness";
import { stageWords } from "../../../model/content/says";
import { EACH_OWN, otherWayWords, sendVia } from "../../../store/content";
import { InstallPanel } from "./InstallPanel";

const WAYS: SendWay[] = [
  { via: "cable", before: [] },
  { via: "infrared", before: ["turn infrared on (Menu › Connectivity › Infrared)"] },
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
async function panel(ways: SendWay[], view: ContentView | null = null) {
  const h = await started({ tickMs: 20, still: true });
  await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
  await running(h);
  const queue = vi.fn();
  h.core.queue = queue;
  act(() => {
    const p = h.store.getState().phone;
    if (p) h.store.setState({ phone: { ...p, face: { ...p.face, send_ways: ways } } });
    h.store.setState({ content: { available: true, view, open: true } });
  });
  renderIn(h, <InstallPanel />);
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
    expect(within(head).getByText(/^First, on the phone: turn infrared on/)).toBeInTheDocument();
    // back to each kind's own: nothing kept, no step
    fireEvent.change(box, { target: { value: "" } });
    expect(h.store.getState().phone?.options.send_by).toBe("");
    expect(queue).toHaveBeenLastCalledWith({ op: "prefer", via: null });
    expect(within(head).queryByText(/^First, on the phone/)).toBeNull();
  });

  it("is not offered where the phone takes content one way, or its ways are not known", async () => {
    await panel([{ via: "cable", before: [] }]);
    expect(screen.queryByLabelText("Send by")).toBeNull();
    document.body.innerHTML = "";
    await panel([]);
    expect(screen.queryByLabelText("Send by")).toBeNull();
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
    expect(screen.queryByText(/doesn't take this kind/)).toBeNull();
    fireEvent.change(screen.getByLabelText("Send by"), { target: { value: "infrared" } });
    expect(screen.getByText("Infrared doesn't take this kind: it goes by cable.")).toBeInTheDocument();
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
    ).toEqual(["Install again", "Remove"]);
    fireEvent.click(card(SONG.title).getByRole("button", { name: "Cancel" }));
    expect(queue).toHaveBeenLastCalledWith({ op: "cancel", item: 1 });
    fireEvent.click(screen.getByRole("button", { name: "Cancel all" }));
    expect(queue).toHaveBeenLastCalledWith({ op: "cancel_all" });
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
    ).toEqual(["Install again", "Remove"]);
    expect(screen.getByRole("button", { name: "Cancel all" })).toBeDisabled();
    expect(stageWords({ ...SONG, stage: { stage: "cancelled", words: "" } })).toBe("Cancelled");
  });
});
