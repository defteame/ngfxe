// SPDX-License-Identifier: MPL-2.0
// The folders of a phone's memory card in *All files*: one made in the folder shown, its name asked, and one deleted with all
// there is in it, asked about first; a running phone switched off once for each.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../test/app";
import { loadCardAsks, loadFilesSection } from ".";

beforeAll(async () => {
  await Promise.all([loadFilesSection(), loadCardAsks()]);
});

const region = () => screen.getByRole("region", { name: "Phone content" });
const names = () =>
  [...within(region()).getByRole("list", { name: "Files" }).children].map(
    (li) => li.querySelector("[dir=auto]")?.textContent,
  );

/** The card of a running phone whose files go there alone, in *All files*, and its folder `path`. */
async function card(...path: string[]) {
  const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, card: "songs", cardOnly: true } });
  act(() => {
    h.store.getState().setMenu(true, "files");
  });
  const user = userEvent.setup();
  await user.click(await within(region()).findByRole("button", { name: /^All files/ }));
  for (const name of ["Memory card (E:)", ...path])
    await user.click(
      await within(region()).findByRole("button", { name: new RegExp(`^${name.replace(/[()]/g, "\\$&")}`) }),
    );
  return { h, user };
}

describe("the folders of a memory card", () => {
  it("are made by a name that is free there, the phone switched off once for it", async () => {
    const { h, user } = await card();
    const made = vi.spyOn(h.core, "cardFolder");
    const restart = vi.spyOn(h.store.getState(), "restart");
    await user.click(within(region()).getByRole("button", { name: "New folder…" }));
    const ask = within(await screen.findByRole("dialog", { name: "New folder" }));
    expect(ask.getByText(/The phone is switched off, the folder is made, and the phone starts again\./)).toBeVisible();
    const go = ask.getByRole("button", { name: "Switch off and create" });
    expect(go).toBeDisabled();
    const name = ask.getByRole("textbox", { name: "Name" });
    await user.type(name, "sounds");
    expect(ask.getByText("There is a file or folder with this name already.")).toBeVisible();
    expect(go).toBeDisabled();
    await user.clear(name);
    await user.type(name, "Holiday 2004");
    await user.click(go);
    await waitFor(() => {
      expect(names()).toContain("Holiday 2004");
    });
    expect(made).toHaveBeenCalledTimes(1);
    expect(made.mock.calls[0]?.[1].held).toMatchObject({ path: [], card: true });
    expect(restart).toHaveBeenCalledTimes(1);
  });

  it("are deleted with all in them, which is said first; none of the phone's own system folders is", async () => {
    const { h, user } = await card();
    const gone = vi.spyOn(h.core, "cardDelete");
    expect(within(region()).queryByRole("button", { name: "Delete…: System" })).toBeNull();
    await user.click(within(region()).getByRole("button", { name: "Delete…: Sounds" }));
    const ask = within(
      await screen.findByRole("alertdialog", { name: "Delete the folder Sounds from the memory card?" }),
    );
    expect(
      ask.getByText(/^1 file in it goes too\..*The phone is switched off for it, and starts again\./),
    ).toBeVisible();
    await user.click(ask.getByRole("button", { name: "Switch off and delete" }));
    await waitFor(() => {
      expect(names()).not.toContain("Sounds");
    });
    expect(gone).toHaveBeenCalledTimes(1);
    expect(gone.mock.calls[0]?.[1]).toEqual([]);
    expect(gone.mock.calls[0]?.[2]?.map((f) => f.held.path)).toEqual([["Sounds"]]);
    expect(names()).toContain("Videos");
  });

  it("are not made or deleted on the phone's own drives", async () => {
    const { user } = await card();
    await user.click(within(region()).getByRole("button", { name: "Back to All files" }));
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
    await user.click(within(region()).getByRole("button", { name: /^Phone memory/ }));
    expect(within(region()).queryByRole("button", { name: "New folder…" })).toBeNull();
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
  });
});
