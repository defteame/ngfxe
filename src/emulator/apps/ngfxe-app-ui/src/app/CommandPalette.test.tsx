// SPDX-License-Identifier: MPL-2.0
// Who has the keyboard once the command palette is closed, a phone running.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { expect, it } from "vitest";

import { runningPhone } from "../test/app";

/** The palette opened by its keys. */
async function opened(user: UserEvent) {
  await user.keyboard("{Control>}k{/Control}");
  await screen.findByRole("dialog");
}

/** Waits until it is gone and `el` has the keyboard. */
const backAt = (el: HTMLElement) =>
  waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(el).toHaveFocus();
  });

it("goes back to what had it, on the page or the phone; after a command, to the phone", async () => {
  await runningPhone();
  const user = userEvent.setup();
  const phone = screen.getByRole("application");
  const privacy = within(screen.getByRole("banner")).getByRole("button", { name: "Privacy" });
  privacy.focus();
  await opened(user);
  await user.keyboard("{Escape}");
  await backAt(privacy);
  phone.focus();
  await opened(user);
  await user.keyboard("{Escape}");
  await backAt(phone);
  privacy.focus();
  await opened(user);
  await user.keyboard("Pause{Enter}");
  await backAt(phone);
});
