// SPDX-License-Identifier: MPL-2.0
// *Sound buffer* in the running phone's Status section: its five choices, the browser's 1.5 s chosen, its cost beside
// it; a choice kept in this browser and given to the core at once.

import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { QUEUE_COST } from "../../store/audioQueue";
import { MEDIA_GROUP } from "../../store/store";
import { type Harness } from "../../test/harness";
import { runningPhone } from "../../test/app";

async function phone(): Promise<Harness> {
  const h = await runningPhone("dies/ab12-0100/r3/final.nor");
  act(() => {
    h.store.getState().setMenu(true, "status", MEDIA_GROUP);
  });
  return h;
}

describe("the sound's queue, set in the Status section", () => {
  it("offers off, adaptive, 0.4, 0.8, 1.5 and 2 s, the browser's 1.5 s chosen, its cost beside it", async () => {
    await phone();
    const select = await screen.findByRole("combobox", { name: "Sound buffer" });
    expect(
      within(select)
        .getAllByRole("option")
        .map((o) => [o.getAttribute("value"), o.textContent]),
    ).toEqual([
      ["0", "Off"],
      ["adaptive", "Adaptive"],
      ["400", "0.4 s"],
      ["800", "0.8 s"],
      ["1500", "1.5 s"],
      ["2000", "2 s"],
    ]);
    expect(select).toHaveValue("1500");
    expect(screen.getByText(QUEUE_COST)).toBeInTheDocument();
  });

  it("takes 2 s and 0.8 s: kept in this browser, given the core at once", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const said = vi.spyOn(h.core, "setAudioQueue");
    const select = await screen.findByRole("combobox", { name: "Sound buffer" });
    await user.selectOptions(select, "2000");
    expect(h.store.getState().audioQueue).toBe(2000);
    expect(h.deps.stored.get("ngfxe.audioQueue")).toBe("2000");
    expect(said).toHaveBeenLastCalledWith(2000);
    expect(select).toHaveValue("2000");
    await user.selectOptions(select, "0.8 s");
    expect(h.store.getState().audioQueue).toBe(800);
    expect(h.deps.stored.get("ngfxe.audioQueue")).toBe("800");
    expect(said).toHaveBeenLastCalledWith(800);
    // adaptive: kept as its word, given the core as the cushion it arms, adaptive
    await user.selectOptions(select, "Adaptive");
    expect(h.store.getState().audioQueue).toBe("adaptive");
    expect(h.deps.stored.get("ngfxe.audioQueue")).toBe("adaptive");
    expect(said).toHaveBeenLastCalledWith(1500, undefined, true);
    expect(select).toHaveValue("adaptive");
  });
});
