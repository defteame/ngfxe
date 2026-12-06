// SPDX-License-Identifier: MPL-2.0
// Wave messaging, illustrated on the demo core: the dialog and its swing, and the Phone menu offering it only on a
// phone with a functional cover's contacts (the demo's has none).

import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Harness } from "../../../test/harness";
import { runningPhone } from "../../../test/app";

/** The demo's phone running, the page on it. */
const phone = () => runningPhone();

/** The dialog opened, as the Phone menu's item opens it. */
async function opened(h: Harness): Promise<HTMLElement> {
  act(() => {
    h.store.getState().openDialog("wave");
  });
  return screen.findByRole("dialog", { name: /Wave a message/ });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("wave messaging, illustrated", () => {
  it("says the emulator draws it, not the cover's software", async () => {
    const h = await phone();
    const d = await opened(h);
    expect(d.textContent).toContain("Drawn by the emulator, not the cover's software.");
    // the longer account (the cover's motion games not offered) is said no more
    expect(d.textContent).not.toContain("are not offered");
  });

  it("keeps fifteen characters and shows the still on asking", async () => {
    const user = userEvent.setup();
    const h = await phone();
    await opened(h);
    const field = screen.getByLabelText("Message");
    await user.clear(field);
    await user.type(field, "hello from the fun shell");
    expect((field as HTMLInputElement).value).toHaveLength(15);
    await user.click(screen.getByRole("button", { name: "Still" }));
    expect(screen.getByText(/15 of 15 characters/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Swing" })).toBeTruthy();
  });

  it("starts in the still under reduced motion", async () => {
    vi.stubGlobal(
      "matchMedia",
      (q: string) =>
        ({
          matches: q.includes("reduce"),
          media: q,
          addEventListener: () => undefined,
          removeEventListener: () => undefined,
        }) as unknown as MediaQueryList,
    );
    const h = await phone();
    await opened(h);
    expect(screen.getByRole("button", { name: "Swing" })).toBeTruthy();
  });

  it("is not in the Phone menu of a phone with no cover's contacts", async () => {
    const user = userEvent.setup();
    await phone();
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    expect(screen.queryByRole("menuitem", { name: /Wave a message/ })).toBeNull();
  });
});
