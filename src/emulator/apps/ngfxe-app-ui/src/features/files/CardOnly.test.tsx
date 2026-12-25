// SPDX-License-Identifier: MPL-2.0
// Phone content of a phone whose files go on its memory card alone (the demo core's `cardonly`): added from anywhere, the
// phone switched off for it, said where they are on the phone, and deleted from the card in one switching off; its own
// memory's files are deleted on the phone, and its lists are not read.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore, type MockOptions } from "../../core/mock";
import type { Core, CoreEventName, PhoneFolder } from "../../core/types";
import { dropWords } from "../../store/content";
import { runningPhone } from "../../test/app";
import { renderIn, started, type Harness } from "../../test/harness";
import { loadCardAsks, loadExportDialog, loadFilesSection, loadMemoryCardDialog } from ".";

beforeAll(async () => {
  await Promise.all([loadFilesSection(), loadCardAsks(), loadMemoryCardDialog(), loadExportDialog()]);
});

const region = () => screen.getByRole("region", { name: "Phone content" });
const game = new File(["x".repeat(2100)], "Game.jar");
const photo = new File(["y".repeat(900)], "Lake.jpg", { type: "image/jpeg" });

async function section(mock: MockOptions = {}, change?: (core: Core) => void) {
  const all: MockOptions = { tickMs: 20, card: "songs", cardOnly: true, ...mock };
  const core = createMockCore(all);
  change?.(core);
  const h = await runningPhone("phone:everyday", { mock: all, core });
  act(() => {
    h.store.getState().setMenu(true, "files");
  });
  return { h, user: userEvent.setup() };
}

type User = ReturnType<typeof userEvent.setup>;
const open = async (user: User, name: RegExp) => {
  await user.click(await within(region()).findByRole("button", { name }));
};
const back = async (user: User) => {
  await user.click(within(region()).getByRole("button", { name: /^Back to / }));
};
const add = () => within(region()).getByRole("button", { name: "Add files…" });
const input = () => screen.getByLabelText<HTMLInputElement>("Files for the memory card");
const KEPT = "Files in the phone's memory are deleted on the phone.";

describe("Phone content of a phone whose files go on its memory card", () => {
  it("adds from anywhere, any file, and has no lists it can't read", async () => {
    const { user } = await section();
    const kinds = within(await within(region()).findByRole("group", { name: "Kinds" }));
    await waitFor(() => {
      expect(kinds.getAllByRole("button").map((b) => b.textContent.replace(/(\d|None).*$/, ""))).toEqual([
        "Photos and videos",
        "Pictures",
        "Sounds",
        "Music",
        "Apps and games",
        "Themes",
        "All files",
      ]);
    });
    expect(within(region()).queryByText(/^Start the phone/)).toBeNull();
    expect(add()).toBeEnabled();
    expect(input()).not.toHaveAttribute("accept");
    await open(user, /^Themes/);
    expect(add()).toBeEnabled();
    await back(user);
    await open(user, /^All files/);
    expect(within(region()).getByText("Files are added to the phone's memory card.")).toBeInTheDocument();
    expect(within(region()).getByText("Phone memory: 2.2 MB free")).toBeInTheDocument();
    await open(user, /^Gallery/);
    expect(add()).toBeEnabled();
    expect(screen.getByLabelText("Files for the memory card")).toBeInTheDocument();
  });

  it("asks, switches the phone off once, and says where the app is on the phone until that is closed", async () => {
    const { h, user } = await section();
    const put = vi.spyOn(h.core, "cardAdd");
    const restart = vi.spyOn(h.store.getState(), "restart");
    await within(region()).findByRole("group", { name: "Kinds" });
    await user.upload(input(), [game]);
    const ask = await screen.findByRole("alertdialog", { name: "Switch the phone off to add to its card?" });
    await user.click(within(ask).getByRole("button", { name: "Switch off and add" }));
    const said = await within(region()).findByText(
      "Game.jar is on the memory card. To install it, open it on the phone: Menu › Tools › File mngr., then press right to reach the memory card.",
    );
    expect(put).toHaveBeenCalledWith(h.store.getState().phone?.key, null, [game]);
    expect(restart).toHaveBeenCalledTimes(1);
    // it stays while the phone starts again, and nothing else says it
    await waitFor(() => {
      expect(h.store.getState().phone?.state).toBe("running");
    });
    expect(said).toBeInTheDocument();
    expect(screen.queryByText("Put Game.jar on the memory card")).toBeNull();
    await user.click(within(region()).getByRole("button", { name: "Close" }));
    expect(within(region()).queryByText(/is on the memory card/)).toBeNull();
    // it is listed among the apps
    await open(user, /^Apps and games/);
    expect(await within(region()).findByRole("listitem", { name: "Game.jar" })).toBeInTheDocument();
  });

  it("names the card's folder as the phone does", async () => {
    const { user } = await section();
    await within(region()).findByRole("group", { name: "Kinds" });
    await user.upload(input(), [new File(["z"], "Bell.mp3")]);
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    expect(
      await within(region()).findByText(
        "Bell.mp3 is on the memory card, in Sound clips. To open it on the phone: Menu › Tools › File mngr., then press right to reach the memory card.",
      ),
    ).toBeInTheDocument();
  });

  it("says that no card is in before any file is asked for, with the way to put one in", async () => {
    const { h, user } = await section({ card: "none" });
    const put = vi.spyOn(h.core, "cardAdd");
    const pick = vi.spyOn(HTMLInputElement.prototype, "click");
    await within(region()).findByRole("group", { name: "Kinds" });
    await user.click(add());
    const ask = await screen.findByRole("alertdialog", {
      name: "Files go onto a memory card, and there is none in the phone",
    });
    expect(pick).not.toHaveBeenCalled();
    pick.mockRestore();
    await user.click(within(ask).getByRole("button", { name: "Memory card…" }));
    expect(await screen.findByRole("dialog", { name: "Memory card" })).toHaveTextContent("No card in the phone");
    expect(put).not.toHaveBeenCalled();
  });

  it("deletes several of the card's files in one switching off, asked once, and none of the phone's own", async () => {
    const { h, user } = await section();
    const gone = vi.spyOn(h.core, "cardDelete");
    const cable = vi.spyOn(h.core, "deleteFiles");
    const restart = vi.spyOn(h.store.getState(), "restart");
    await open(user, /^Photos and videos/);
    // the phone's own have no Delete…, and why is said once
    expect(await within(region()).findByRole("button", { name: "Delete…: Trip.3gp" })).toBeEnabled();
    expect(within(region()).queryByRole("button", { name: "Delete…: Image001.jpg" })).toBeNull();
    expect(within(region()).getAllByText(KEPT)).toHaveLength(1);
    await back(user);
    await user.upload(input(), [photo, game]);
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    await within(region()).findByText(/^2 files are on the memory card\. To install Game\.jar, open it on the phone/);
    restart.mockClear();
    await open(user, /^Photos and videos/);
    await user.click(await within(region()).findByRole("checkbox", { name: "Choose Lake.jpg" }));
    await user.click(within(region()).getByRole("checkbox", { name: "Choose Trip.3gp" }));
    await user.click(within(region()).getByRole("button", { name: "Delete…" }));
    const ask = await screen.findByRole("alertdialog", { name: "Delete Trip.3gp and Lake.jpg from the memory card?" });
    expect(ask).toHaveTextContent(
      "The memory card is under the phone's battery. The phone is switched off for it, and starts again.",
    );
    await user.click(within(ask).getByRole("button", { name: "Switch off and delete" }));
    await waitFor(() => {
      expect(gone).toHaveBeenCalledTimes(1);
    });
    expect(gone.mock.calls[0]?.[1].map((f) => f.name)).toEqual(["Trip.3gp", "Lake.jpg"]);
    expect(cable).not.toHaveBeenCalled();
    expect(restart).toHaveBeenCalledTimes(1);
    await waitFor(() => {
      expect(within(region()).queryByRole("listitem", { name: "Trip.3gp" })).toBeNull();
    });
  });

  it("takes files on its card where its own memory can't be read, and says why it is not listed", async () => {
    const { user } = await section({ phoneFiles: "unread" });
    expect(await within(region()).findByText("This phone's memory can't be read.")).toBeInTheDocument();
    expect(add()).toBeEnabled();
    await open(user, /^All files/);
    expect(await within(region()).findByRole("button", { name: /^Memory card/ })).toBeInTheDocument();
    expect(within(region()).queryByRole("button", { name: /^Gallery/ })).toBeNull();
    expect(within(region()).queryByText(KEPT)).toBeNull();
  });

  it("lists no contacts, messages, calendar or calls to export", async () => {
    const { user } = await section();
    await user.click(within(region()).getByRole("button", { name: "Export all content…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    expect(await dialog.findByRole("checkbox", { name: "Apps and games" })).toBeChecked();
    expect(dialog.queryByRole("checkbox", { name: "Contacts" })).toBeNull();
    expect(dialog.queryByText("Start the phone to include them.")).toBeNull();
  });

  it("offers Add files… in Actions, with no install queue", async () => {
    const { h, user } = await section();
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    const actions = within(screen.getByRole("region", { name: "Actions" }));
    expect(actions.queryByRole("button", { name: "Install queue" })).toBeNull();
    await user.click(actions.getByRole("button", { name: "Add files…" }));
    expect(h.deps.picked).toEqual(["card"]);
    act(() => {
      h.store.getState().installFiles([game]);
    });
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    // Phone content opens on what goes on
    expect(await within(region()).findByText(/^Game\.jar is on the memory card/)).toBeInTheDocument();
  });
});

describe("Files dropped on such a phone", () => {
  const words = (h: Harness, folder: PhoneFolder | null = null) => dropWords(h.store.getState(), "unknown", folder);
  const sounds: PhoneFolder = {
    folder: ["Memory card", "Sound clips"],
    held: { path: ["Sounds"], words: "Memory card › Sound clips", card: true },
  };

  it("go on its card, which the drop says before, and none where no card is in", async () => {
    const { h, user } = await section();
    expect(words(h)).toEqual({
      kind: "install",
      title: "Drop to put on the memory card",
      lines: ["The phone is switched off for it, and starts again"],
    });
    expect(words(h, sounds).title).toBe("Drop to put into Memory card › Sound clips");
    act(() => {
      h.store.getState().setMenu(false);
      h.store.getState().dropFiles({ content: [game], firmware: [], skins: [] });
    });
    const put = vi.spyOn(h.core, "cardAdd");
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    await waitFor(() => {
      expect(put).toHaveBeenCalledWith(h.store.getState().phone?.key, null, [game]);
    });
  });

  it("are turned down where no card is in, and why", async () => {
    const { h } = await section({ card: "none" });
    expect(words(h)).toEqual({
      kind: "power-on",
      title: "No memory card in the phone",
      lines: ["Files go onto a memory card, and there is none in the phone"],
    });
    act(() => {
      h.store.getState().dropFiles({ content: [game], firmware: [], skins: [] });
    });
    expect(
      await screen.findByRole("alertdialog", { name: "Files go onto a memory card, and there is none in the phone" }),
    ).toBeInTheDocument();
  });

  it("are the host's to hold where its window takes them, and its dialog picks them", async () => {
    const into = vi.fn();
    const picked = vi.fn(() => Promise.resolve(true));
    let given: (e: { folder: null }) => void = () => undefined;
    const { h, user } = await section({ desktop: true }, (core) => {
      core.dropInto = into;
      core.pickCardFiles = picked;
      const on = core.on.bind(core) as (event: CoreEventName, cb: (payload: unknown) => void) => () => void;
      core.on = ((event: CoreEventName, cb: (payload: unknown) => void) => {
        if (event === "cardFiles") given = cb;
        return on(event, cb);
      }) as Core["on"];
    });
    expect(into).toHaveBeenLastCalledWith(null, true);
    const put = vi.spyOn(h.core, "cardAdd");
    act(() => {
      given({ folder: null });
    });
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    await waitFor(() => {
      expect(put).toHaveBeenLastCalledWith(h.store.getState().phone?.key, null, []);
    });
    expect(picked).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(add()).toBeEnabled();
    });
    await user.click(add());
    expect(await screen.findByRole("button", { name: "Switch off and add" })).toBeInTheDocument();
    expect(picked).toHaveBeenCalledTimes(1);
  });
});

describe("The same phone, stopped", () => {
  it("takes files from anywhere with nothing asked, and says how to install one once it runs", async () => {
    const h = await started({ tickMs: 20, card: "songs", cardOnly: true });
    renderIn(h, <App />);
    const user = userEvent.setup();
    const put = vi.spyOn(h.core, "cardAdd");
    await user.click(await screen.findByRole("button", { name: "Actions for Everyday phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Phone content…" }));
    await screen.findByRole("group", { name: "Kinds" });
    expect(screen.queryByText(/^Start the phone/)).toBeNull();
    await user.upload(input(), [game]);
    expect(
      await screen.findByText(
        "Game.jar is on the memory card. To install it, start the phone and open it there: Menu › Tools › File mngr., then press right to reach the memory card.",
      ),
    ).toBeInTheDocument();
    expect(put).toHaveBeenCalledWith("phone:everyday", null, [game]);
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});
