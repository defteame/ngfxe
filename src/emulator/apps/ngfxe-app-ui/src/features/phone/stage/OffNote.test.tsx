// SPDX-License-Identifier: MPL-2.0
// What the page says of a phone that was switched off: the same words and the same button in the same place whatever
// phone it is, whatever switched it off and however large the window is, and nothing while it is on or on its way.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { page } from "../../../test/page";

const note = () => document.querySelector<HTMLElement>("[data-off-note]");
const status = (h: Harness) => h.store.getState().phone?.status;
const SOON = { timeout: 5000 };

afterEach(() => {
  vi.restoreAllMocks();
  page(1024, 768);
  vi.restoreAllMocks();
});

/** The phone's power key held for as long as a person holds it, on the core. */
async function holdPower(h: Harness) {
  const key = h.store.getState().phone?.face.names.indexOf("power") ?? -1;
  act(() => {
    h.core.pressKey(key, true);
  });
  await act(() => new Promise((ok) => setTimeout(ok, 1100)));
  act(() => {
    h.core.pressKey(key, false);
  });
}
/** *Switch on or off* of the menu. */
function command(h: Harness) {
  act(() => {
    h.store.getState().runCommand("power");
  });
}

type Off = (h: Harness) => Promise<void> | void;
const WAYS: [string, Off, Parameters<typeof page>][] = [
  ["by its key, on a phone's window", holdPower, [390, 844, true]],
  ["by the menu, on a phone's window", command, [390, 844, true]],
  ["by its key, on a phone's window on its side", holdPower, [844, 390, true]],
  ["by its key, on a computer", holdPower, [1280, 800, false]],
  ["by the menu, on a computer", command, [1280, 800, false]],
  ["by the menu, on a tablet", command, [820, 1180, true]],
];

describe("a phone that was switched off", () => {
  it.each(WAYS)("is told of at the stage's foot, off %s, and comes back by the button there", async (_, off, at) => {
    page(...at);
    const h = await runningPhone("phone:everyday");
    expect(status(h)?.powered).toBe(true);
    expect(note()).toBeNull();
    await off(h);
    await waitFor(() => {
      expect(note()).not.toBeNull();
    }, SOON);
    expect(note()?.closest("[data-note-strip]")).not.toBeNull();
    expect(note()?.closest("[data-phone-room]")).toBeNull();
    expect(note()?.dataset.offNote).toBe("phone");
    expect(within(note() ?? document.body).getByRole("status")).toHaveTextContent(/^The phone is off$/);
    // one press: the button goes with it, before the phone is on, so a second press can't switch it off again
    fireEvent.click(screen.getByRole("button", { name: "Switch it on" }));
    expect(note()).toBeNull();
    expect(status(h)?.powered).toBe(false);
    expect(document.querySelector("[data-phone-keys]")).toHaveFocus();
    await waitFor(() => {
      expect(status(h)?.powered).toBe(true);
    }, SOON);
    expect(note()).toBeNull();
  });

  it("stays off as the finger that held its power key lifts over the button that came up under it", async () => {
    page(393, 700, true);
    const h = await runningPhone("phone:everyday");
    await holdPower(h);
    const on = await screen.findByRole("button", { name: "Switch it on" }, SOON);
    // the browser gives the click to what is there as the finger lifts, whatever the press began on
    fireEvent.click(on, { detail: 1 });
    expect(note()).not.toBeNull();
    expect(status(h)?.powered).toBe(false);
    fireEvent.pointerDown(on);
    fireEvent.click(on, { detail: 1 });
    expect(note()).toBeNull();
    await waitFor(() => {
      expect(status(h)?.powered).toBe(true);
    }, SOON);
  });

  it("is told of on a phone whose list switched it off, and at once when it is off again right after", async () => {
    const h = await runningPhone("phone:wide", { mock: { tickMs: 20, skins: "wide" } });
    const tap = (name: string) => {
      act(() => {
        const key = h.store.getState().phone?.face.names.indexOf(name) ?? -1;
        h.core.pressKey(key, true);
        h.core.pressKey(key, false);
      });
    };
    tap("power");
    // it shows its list still
    expect(note()).toBeNull();
    tap("select");
    await waitFor(() => {
      expect(note()?.dataset.offNote).toBe("phone");
    }, SOON);
    fireEvent.click(screen.getByRole("button", { name: "Switch it on" }));
    await waitFor(() => {
      expect(status(h)?.powered).toBe(true);
    }, SOON);
    expect(note()).toBeNull();
    tap("power");
    tap("select");
    await waitFor(() => {
      expect(status(h)?.powered).toBe(false);
    }, SOON);
    expect(note()?.dataset.offNote).toBe("phone");
  });

  it("is told of again where it stayed off, and not while the stop dialog switches it off", async () => {
    // held still: no key switches it, and its time stands
    const h = await runningPhone("phone:everyday", { mock: { still: true } });
    const seen = (next: object, pulse = 0) => {
      act(() => {
        h.store.setState((s) => ({
          phone: s.phone && { ...s.phone, status: { ...s.phone.status, ...next } },
          pulse: { ...s.pulse, guest_ms: s.pulse.guest_ms + pulse },
        }));
      });
    };
    act(() => {
      h.store.setState((s) => ({
        phone: s.phone && { ...s.phone, startAsk: { held: null, asked: null, charges: false } },
      }));
    });
    seen({ powered: false });
    expect(note()).not.toBeNull();
    act(() => {
      h.store.setState({ switchingOff: true });
    });
    expect(note()).toBeNull();
    // and its key does nothing here
    const runCommand = vi.fn();
    act(() => {
      h.store.setState({ switchingOff: false, runCommand });
    });
    fireEvent.click(screen.getByRole("button", { name: "Switch it on" }));
    expect(runCommand).toHaveBeenCalledWith("power");
    expect(note()).toBeNull();
    seen({}, 4_900);
    expect(note()).toBeNull();
    seen({}, 200);
    expect(note()).not.toBeNull();
  });
});
