// SPDX-License-Identifier: MPL-2.0
// What the page says while a communicator's telephone is being switched on: in the strip over a phone's bar, in the
// status bar of a computer, at the foot of its full screen, as long as it lasts; and that the bar's lid opens the phone
// meanwhile, which gives it up.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { page } from "../../../test/page";

const WORDS = "Switching the telephone on…";
const note = () => document.querySelector<HTMLElement>("[data-telephone-note]");
const lid = () => {
  const el = document.querySelector<HTMLElement>("[data-pose-switch]");
  if (el === null) throw new Error("no lid");
  return el;
};

/** The communicator with its telephone off, in `pose`. */
async function off(pose: number): Promise<Harness> {
  const h = await runningPhone("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
  act(() => {
    h.store.getState().setPose(0);
  });
  act(() => {
    h.store.getState().pressPower();
  });
  await waitFor(() => {
    expect(h.store.getState().phone?.status.telephone).toBe(false);
  });
  act(() => {
    h.store.getState().setPose(pose);
  });
  return h;
}
const ask = (h: Harness) => {
  act(() => {
    h.store.getState().switchTelephoneOn();
  });
};
const status = (h: Harness) => h.store.getState().phone?.status;

describe("a telephone being switched on", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    page(1024, 768);
    vi.restoreAllMocks();
  });

  it("is said in the strip over a phone's bar until it is on, once", async () => {
    page(390, 844, true);
    const h = await off(0);
    expect(note()).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Switch it on" }));
    expect(note()?.closest("[data-note-strip]")).not.toBeNull();
    expect(screen.getAllByText(WORDS)).toHaveLength(1);
    expect(within(note() ?? document.body).getByRole("status")).toHaveTextContent(WORDS);
    // the lid stays the person's meanwhile
    expect(lid()).toBeEnabled();
    await waitFor(() => {
      expect(status(h)?.telephone).toBe(true);
      expect(note()).toBeNull();
    });
  });

  it("is given up by the bar's lid, which opens the phone, and the words go", async () => {
    page(390, 844, true);
    const h = await off(1);
    ask(h);
    // closed for its key, at once; nothing is waited for before the lid is pressed: on a slow computer the telephone
    // would be on by then, and the phone open again
    expect(status(h)?.pose).toBe(0);
    expect(note()).not.toBeNull();
    const cmd = vi.spyOn(h.core, "command");
    expect(lid()).toHaveAccessibleName("Open lid");
    fireEvent.click(lid());
    expect(cmd).toHaveBeenCalledWith({ cmd: "pose", pose: 1 });
    await waitFor(() => {
      expect(status(h)).toMatchObject({ pose: 1, telephone: false });
      expect(h.store.getState().phone?.telephoneTo).toBeNull();
      expect(note()).toBeNull();
    });
    expect(screen.queryByText(WORDS)).toBeNull();
    // and it stays so: the key was let go
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 1800));
    });
    expect(status(h)).toMatchObject({ pose: 1, telephone: false });
  });

  it("is said in a computer's status bar, which leaves the strip empty, and in the strip in full screen", async () => {
    page(1280, 800);
    const h = await off(0);
    const hint = () => document.querySelector("[data-hint] [data-hint-words]")?.textContent;
    act(() => {
      const { notice } = h.store.getState();
      if (notice !== null) h.store.getState().clearNotice(notice.id);
    });
    ask(h);
    expect(hint()).toBe(WORDS);
    expect(note()).toBeNull();
    expect(screen.getAllByRole("status").map((e) => e.textContent)).toContain(WORDS);
    act(() => {
      h.store.getState().setImmersive(true);
    });
    expect(note()).toHaveTextContent(WORDS);
    expect(note()?.closest("[data-note-strip]")).not.toBeNull();
  });
});
