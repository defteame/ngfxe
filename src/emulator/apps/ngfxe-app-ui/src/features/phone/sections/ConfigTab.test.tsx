// SPDX-License-Identifier: MPL-2.0
// The running phone's Configuration on the demo core. A phone with a slot for a memory card: its *Memory card* row says
// what is in the slot, and *Change…* opens *Memory card…*; a phone without a slot has no such row. A phone started
// straight from its flash image (as the desktop app's `ngfxe-desktop IMAGE` starts one): it has no card of its own, so
// its image says what the phone is and which DSP it may run.
// @vitest-environment happy-dom
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { CardSlot, PhoneCard } from "../../../core/types";
import { runningPhone } from "../../../test/app";
import { renderIn, runningStore } from "../../../test/harness";
import { ConfigTab } from "./ConfigTab";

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

/** The running phone's Configuration, its slot holding `slot` (none: a phone without one), its *SIM and power* open. */
async function configured(slot: CardSlot | undefined) {
  const h = await runningStore();
  const state = h.store.getState();
  const session = state.phone;
  const library = state.library;
  if (session === null || library === null) throw new Error("no phone running");
  // the demo's phone runs from a flash image: a phone instance of its key, with the slot or without
  const phones = [
    ...library.phones.filter((p) => p.key !== session.key),
    { ...demoPhone, key: session.key, ...(slot === undefined ? {} : { card_slot: slot }) },
  ];
  const phone = { ...session, face: { ...session.face, card_slot: slot !== undefined } };
  act(() => {
    h.store.setState({ library: { ...library, phones }, phone });
  });
  renderIn(h, <ConfigTab phone={phone} />);
  const user = userEvent.setup();
  const head = screen.getByRole("button", { name: "SIM and power" });
  const s = head.closest("[data-config-section]");
  if (!(s instanceof HTMLElement)) throw new Error("no section SIM and power");
  // open where it is not (a section keeps its own state)
  if (head.getAttribute("aria-expanded") !== "true") await user.click(head);
  return { h, user, key: session.key, s };
}

describe("the running phone's Configuration", () => {
  it("has a Memory card row saying what is in the slot, and Change… opens Memory card…", async () => {
    const { h, user, key, s } = await configured({ card: 32_112_640, out: 8_388_608 });
    const row = within(s).getByText("32 MB card in the phone");
    expect(row.closest("[data-card-row]")?.getAttribute("data-card-row")).toBe("32112640");
    await user.click(within(s).getByRole("button", { name: "Change…" }));
    expect(h.store.getState().cardOpen).toBe(key);
  });

  it("says so where the slot is empty", async () => {
    const { s } = await configured({});
    expect(within(s).getByText("No card in the phone")).toBeTruthy();
  });

  it("has no Memory card row on a phone without a slot", async () => {
    const { s } = await configured(undefined);
    expect(within(s).queryByText(/card in the phone/)).toBeNull();
  });
});

const IMAGE = "dies/ab12-0100/r3/final.nor";

describe("the Configuration of a phone started from its image", () => {
  it("says what the phone is, and offers only the DSP its image runs", async () => {
    const h = await runningPhone(IMAGE, { mock: { tickMs: 20, still: true } });
    const user = userEvent.setup();
    expect(h.store.getState().library?.phones.some((p) => p.key === IMAGE)).toBe(false);
    // the image's build runs its own DSP code alone (as the 8310's does)
    act(() => {
      const library = h.store.getState().library;
      if (!library) throw new Error("no library");
      h.store.setState({
        library: { ...library, images: library.images.map((i) => (i.key === IMAGE ? { ...i, dsp: ["lle"] } : i)) },
      });
    });
    const rail = screen.getByRole("navigation", { name: "Menu sections" });
    await user.click(within(rail).getByRole("button", { name: "Configuration" }));
    const section = await screen.findByRole("region", { name: "Configuration" });
    const fact = (id: string) => section.querySelector(`[data-config-fact="${id}"]`)?.textContent;
    expect(fact("model")).toBe("ModelDemo Phone (AB-12)");
    expect(fact("board")).toBe("Hardware revisionHWID 0100");
    // the version kept whole on its line
    expect(fact("firmware")).toBe("FirmwareV 01.00");
    const group = within(section).getByRole("radiogroup", { name: "DSP" });
    const choices = within(group).getAllByRole("radio");
    expect(choices).toHaveLength(1);
    expect(choices[0]).toHaveTextContent(/^LLE /);
    expect(choices[0]).toBeChecked();
  });
});
