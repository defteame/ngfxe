// SPDX-License-Identifier: MPL-2.0
// The memory card's dialog: what is in the slot, a running phone switched off and on again, and no card deleted unasked.
// @vitest-environment happy-dom
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { createMockCore } from "../../core/mock";
import type { CardSlot, MadeCard, NewMemoryCard, PhoneCard } from "../../core/types";
import { renderIn, runningStore } from "../../test/harness";
import { MemoryCardDialog } from "./MemoryCardDialog";

const demoPhone: PhoneCard = {
  key: "",
  name: "My 6230",
  model: "Nokia 6230 (RH-12)",
  product: "RH-12",
  revision: "",
  board: "rh12-0660",
  firmware: "V 05.50",
  image: null,
  made: 0,
  started: 0,
  snapshots: 0,
  lle: true,
  memory: true,
  why: null,
  dsp: null,
};

/** The dialog of the running phone, whose slot holds `slot`; the core's card calls are spies. */
async function opened(slot: CardSlot) {
  const core = createMockCore({ tickMs: 20 });
  const order: string[] = [];
  const close = core.closePhone.bind(core);
  const open = core.open.bind(core);
  core.closePhone = () => {
    order.push("off");
    close();
  };
  core.open = (...a) => {
    order.push("on");
    return open(...a);
  };
  const make = vi.fn((card: NewMemoryCard) => {
    order.push("make");
    return Promise.resolve<MadeCard | null>({ from: card.from });
  });
  const insert = vi.fn(() => {
    order.push("insert");
    return Promise.resolve();
  });
  const takeOut = vi.fn(() => {
    order.push("take out");
    return Promise.resolve();
  });
  core.makeCard = make;
  core.insertCard = insert;
  core.takeOutCard = takeOut;
  const h = await runningStore(undefined, { core });
  const key = h.store.getState().phone?.key ?? "";
  const library = h.store.getState().library;
  if (library === null) throw new Error("no library");
  // the demo's phone runs from a flash image: a phone instance of its key, with the slot
  const phones = [...library.phones.filter((p) => p.key !== key), { ...demoPhone, key, card_slot: slot }];
  act(() => {
    h.store.setState({ library: { ...library, phones } });
    h.store.getState().showCard(key);
  });
  order.length = 0;
  renderIn(h, <MemoryCardDialog />);
  return { h, key, order, make, insert, takeOut };
}

const row = (from: string) => {
  const e = document.querySelector(`[data-card-from="${from}"]`);
  if (e === null) throw new Error(`no choice ${from}`);
  return e;
};

describe("the memory card's dialog", () => {
  it("puts an empty card into a running phone while it is off, and says so first", async () => {
    const t = await opened({});
    expect(screen.getByText("No card in the phone")).toBeTruthy();
    expect(screen.getByText(/switched off and on again/)).toBeTruthy();
    fireEvent.click(row("empty"));
    await waitFor(() => {
      expect(t.order).toEqual(["make", "off", "insert", "on"]);
    });
    expect(t.make).toHaveBeenCalledWith({ from: "empty", mb: 32, files: [] });
    expect(t.insert).toHaveBeenCalledWith(t.key, { from: "empty" }, false);
  });

  it("asks before the card taken out earlier is deleted", async () => {
    const t = await opened({ card: 32_112_640, out: 64_225_280 });
    expect(screen.getByText("32 MB card in the phone")).toBeTruthy();
    fireEvent.click(row("empty"));
    expect(screen.getByText(/the one taken out before \(64 MB\)/)).toBeTruthy();
    expect(t.insert).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Cancel"));
    expect(t.make).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("Take out"));
    fireEvent.click(screen.getByText("Delete it"));
    await waitFor(() => {
      expect(t.takeOut).toHaveBeenCalledWith(t.key, true);
    });
  });

  it("changes the two cards' places without a question", async () => {
    const t = await opened({ card: 32_112_640, out: 64_225_280 });
    fireEvent.click(row("out"));
    await waitFor(() => {
      expect(t.insert).toHaveBeenCalledWith(t.key, { from: "out" }, false);
    });
    expect(t.make).not.toHaveBeenCalled();
  });

  it("leaves the phone running where no card was made, and says why", async () => {
    const t = await opened({});
    t.make.mockImplementationOnce(() => Promise.reject(new Error("The files need 40.0 MB.")));
    fireEvent.click(row("empty"));
    await waitFor(() => {
      // its numbers whole: a no-break space before each unit
      expect(screen.getByRole("alert").textContent).toBe("The files need 40.0\u00a0MB.");
    });
    // the host's dialog given up
    t.make.mockImplementationOnce(() => Promise.resolve(null));
    fireEvent.click(row("files"));
    await waitFor(() => {
      expect(t.h.store.getState().cardBusy).toBe(false);
    });
    expect(t.order).toEqual([]);
  });

  it("starts the phone again where the card was not changed, and says why", async () => {
    const t = await opened({});
    t.insert.mockImplementationOnce(() => Promise.reject(new Error("The disk is full.")));
    fireEvent.click(row("empty"));
    await waitFor(() => {
      expect(t.order).toEqual(["make", "off", "on"]);
    });
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toBe("The disk is full.");
    });
  });
});
