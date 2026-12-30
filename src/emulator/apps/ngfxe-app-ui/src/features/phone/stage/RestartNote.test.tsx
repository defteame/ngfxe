// SPDX-License-Identifier: MPL-2.0
// That changes wait for a restart, in the page's strip (`./RestartNote.tsx`): counted, named where the page is wide,
// for as long as they wait, and the Configuration's to say while that is in sight.

import { act, fireEvent, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { page } from "../../../test/page";

const strip = () => {
  const el = document.querySelector<HTMLElement>("[data-note-strip]");
  if (el === null) throw new Error("no strip");
  return el;
};
const note = () => strip().querySelector<HTMLElement>('[data-restart-bar="stage"]');
const wait = (h: Harness) => {
  act(() => {
    h.store.setState({ pending: { options: { sound: false }, dsp: null } });
  });
};

afterEach(() => {
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

describe("changes that wait for a restart, in the page's strip", () => {
  it("are counted and named, and stand until they are discarded", async () => {
    page(1280, 800, false);
    const h = await runningPhone();
    expect(note()).toBeNull();
    wait(h);
    expect(within(strip()).getByRole("status")).toHaveTextContent(/^Restart to apply 1 change\. \S+/);
    // it stands, so the phone gives it all of its room
    expect(note()).toHaveAttribute("data-rank", "restart");
    expect(note()).not.toHaveAttribute("data-gives");
    fireEvent.click(within(strip()).getByRole("button", { name: "Discard" }));
    expect(h.store.getState().pending).toEqual({ options: {}, dsp: null });
    expect(note()).toBeNull();
  });

  it("are the Configuration's to say while it is in sight", async () => {
    page(1280, 800, false);
    const h = await runningPhone();
    wait(h);
    act(() => {
      h.store.getState().setMenu(true, "config");
    });
    expect(note()).toBeNull();
    act(() => {
      h.store.getState().setMenu(true, "status");
    });
    expect(note()).not.toBeNull();
  });

  it("are applied by its button, on a phone's window too, where the number alone is said", async () => {
    page(390, 844, true);
    const h = await runningPhone();
    const restartNow = vi.fn(() => Promise.resolve());
    act(() => {
      h.store.setState({ restartNow });
    });
    wait(h);
    expect(within(strip()).getByRole("status")).toHaveTextContent(/^Restart to apply 1 change$/);
    fireEvent.click(within(strip()).getByRole("button", { name: "Restart now" }));
    expect(restartNow).toHaveBeenCalledOnce();
  });
});
