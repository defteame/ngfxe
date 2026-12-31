// SPDX-License-Identifier: MPL-2.0
// Phone content of a phone whose files go on its memory card alone (the demo core's `cardonly`): added from anywhere, the
// phone switched off for it, said where they are on the phone, and deleted from the card in one switching off; its own
// memory's files are deleted on the phone, and its lists come with its files.

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { createMockCore, type MockOptions } from "../../core/mock";
import type { Core, CoreEventName, PhoneFolder } from "../../core/types";
import { dropWords } from "../../store/content";
import { runningPhone } from "../../test/app";
import { itemsFor } from "../phone/registry/commands";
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
const KEPT = "To delete files in the phone's memory, use the phone's own menus.";
/** The end of an export, by its words: waited for as long as it goes on. With the drives it has some 570 files, each
 *  shown as it is saved: 7 to 11 s in ordinary runs, over a minute on a computer with much else to do. One that stands
 *  still for a minute is red, long before a test's own 900 s. */
const exported = async (dialog: Pick<typeof screen, "getByText" | "queryByText">, words: string | RegExp) => {
  const far = () => document.querySelector("[data-files-saving]")?.textContent;
  const ended = () => dialog.queryByText(words) !== null;
  while (!ended()) {
    const was = far();
    await waitFor(
      () => {
        expect([ended(), far()]).not.toEqual([false, was]);
      },
      { timeout: 60_000 },
    );
  }
  return dialog.getByText(words);
};

describe("Phone content of a phone whose files go on its memory card", () => {
  it("adds from anywhere, any file, and lists what its files hold", async () => {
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
        "Contacts",
        "Messages",
        "Calendar",
        "Calls",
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
    expect(add()).toBeEnabled();
    expect(screen.getByLabelText("Files for the memory card")).toBeInTheDocument();
  });

  it("counts for All files what they open on, with and without what came with the phone", async () => {
    const { user } = await section();
    const row = () => within(region()).getByRole("button", { name: /^All files/ });
    const opened = async () => {
      await user.click(row());
      const all = await within(region()).findByText(/^\d+ files · /);
      const said = all.textContent;
      await back(user);
      return said;
    };
    await within(region()).findByRole("group", { name: "Kinds" });
    await waitFor(() => {
      expect(row()).toHaveTextContent(/^All files ?\d+ · /);
    });
    const every = row().textContent;
    expect(await opened()).toBe(every.replace(/^All files ?(\d+)/, "$1 files"));
    await user.click(within(region()).getByRole("switch", { name: "Show pre-built content" }));
    await waitFor(() => {
      expect(row()).toHaveTextContent(/^All files ?\d+ · /);
    });
    const own = row().textContent;
    expect(own).not.toBe(every);
    expect(await opened()).toBe(own.replace(/^All files ?(\d+)/, "$1 files"));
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
    // of a phone nothing of the kind is known of, no more than that
    expect(within(region()).queryByText(/Bluetooth/)).toBeNull();
    expect(put).toHaveBeenCalledWith(h.store.getState().phone?.key, null, [game]);
    expect(restart).toHaveBeenCalledTimes(1);
    // it stays while the phone starts again, and nothing else says it
    await waitFor(() => {
      expect(h.store.getState().phone?.state).toBe("running");
    });
    expect(said).toBeInTheDocument();
    expect(screen.queryByText("Game.jar is on the memory card")).toBeNull();
    await user.click(within(region()).getByRole("button", { name: "Close" }));
    expect(within(region()).queryByText(/is on the memory card/)).toBeNull();
    // it is listed beside the apps, as the file it is, and is none of them
    await open(user, /^Apps and games ?\d+ apps, 1 file · /);
    const file = await within(region()).findByRole("listitem", { name: "Game.jar" });
    expect(file).toHaveTextContent(/Memory card.*Java app installer/);
    expect(within(region()).getByText(/^\d+ apps, 1 file · /)).toBeInTheDocument();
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
    expect(within(region()).queryByRole("button", { name: /^Phone memory/ })).toBeNull();
    expect(within(region()).getByRole("button", { name: /^Built-in files/ })).toBeInTheDocument();
    expect(within(region()).queryByText(KEPT)).toBeNull();
  });

  it("lists the contacts, the messages, the calendar and the calls to export", async () => {
    const { user } = await section();
    await user.click(await within(region()).findByRole("button", { name: "Export all content…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    expect(await dialog.findByRole("checkbox", { name: "Apps and games" })).toBeChecked();
    for (const list of [/^Contacts/, /^Text messages/, /^Calendar/, /^Calls/]) {
      expect(dialog.getByRole("checkbox", { name: list })).toBeChecked();
    }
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

describe("The file system of such a phone in an export", () => {
  const SYSTEM = /^File system/;
  const exporting = async (mock: MockOptions = {}, change?: (core: Core) => void) => {
    const { h, user } = await section(mock, change);
    act(() => {
      h.store.getState().showExport("");
    });
    const box = await screen.findByRole("dialog", { name: "Export all content" });
    const dialog = within(box);
    const row = await dialog.findByRole("checkbox", { name: SYSTEM });
    /** What the foot says it comes to; null where it says nothing. */
    const sum = () => dialog.queryByText(/^\d+ files · /)?.textContent ?? null;
    /** The row whole, with how much there is at its end. */
    const words = () => row.closest('[data-slot="check-row"]')?.textContent;
    return { h, user, box, dialog, row, sum, words };
  };

  it.each([
    ["with what came with the phone", true, "File system (C:, E: and Z:)"],
    ["without it", false, "File system (C: and E:)"],
  ])(
    "is the last row, ticked, and counts what is written, %s",
    async (_, prebuilt, name) => {
      const { h, user, box, dialog, row, sum } = await exporting();
      expect(
        within(dialog.getByRole("group", { name: "What to export" }))
          .getAllByRole("checkbox")
          .at(-1),
      ).toBe(row);
      if (!prebuilt) await user.click(dialog.getByRole("switch", { name: "Include pre-built content" }));
      expect(row).toBeChecked();
      expect(row).toHaveAccessibleName(expect.stringContaining(name) as string);
      // the lists and the messages are written as files of other numbers
      for (const other of ["list contacts", "list messages", "list calendar", "list calls", "messages"]) {
        const box1 = box.querySelector(`[data-export-kind="${other}"]`);
        if (box1 !== null) await user.click(box1);
      }
      await waitFor(() => {
        expect(sum()).not.toBeNull();
      });
      const said = sum();
      const out = vi.spyOn(h.core, "exportFiles");
      await user.click(dialog.getByRole("button", { name: "Export" }));
      expect(out.mock.calls[0]?.[1]).toMatchObject({ prebuilt, drives: true });
      expect(await exported(dialog, `Exported ${String(said)}`)).toBeInTheDocument();
    },
    900_000,
  );

  it("is said to hold what no other row has, and left out once it is unticked", async () => {
    const { h, user, dialog, row, sum } = await exporting();
    const only =
      /names and numbers\. System files may hold saved passwords\. Settings and .* are only in the file system/;
    expect(dialog.getByText(only)).toBeInTheDocument();
    const all = sum();
    await user.click(row);
    expect(dialog.queryByText(/passwords/)).toBeNull();
    expect(dialog.getByText(/Settings and profiles.* are not included\.$/)).toBeInTheDocument();
    expect(sum()).not.toBe(all);
    const out = vi.spyOn(h.core, "exportFiles").mockReturnValue(new Promise(() => undefined));
    await user.click(dialog.getByRole("button", { name: "Export" }));
    expect(out.mock.calls[0]?.[1]).not.toHaveProperty("drives");
  });

  it("goes with the lists in the phone's files, also of one that shows its drives over a link", async () => {
    const { h, user, dialog } = await exporting({ drives: true });
    const out = vi.spyOn(h.core, "exportFiles").mockReturnValue(new Promise(() => undefined));
    const read = vi.spyOn(h.core, "readPersonal");
    await user.click(dialog.getByRole("button", { name: "Export" }));
    await waitFor(() => {
      expect(out).toHaveBeenCalledOnce();
    });
    expect(read).not.toHaveBeenCalled();
    const found = out.mock.calls[0]?.[1].personal?.found;
    expect(found?.contacts).not.toHaveLength(0);
    expect(found?.messages).not.toHaveLength(0);
    expect(found?.calls).not.toHaveLength(0);
    expect(found?.calendar?.events).not.toHaveLength(0);
  });

  it("says that the browser has no room for the zip, and what helps", async () => {
    const { h, user, dialog } = await exporting({ saveLarge: true });
    await user.click(dialog.getByRole("button", { name: "Export" }));
    const why = await dialog.findByRole("alert");
    expect(why).toHaveTextContent(
      "This browser can't make a zip file this large. Untick File system, or save single folders from All files.",
    );
    expect(h.deps.saved).toEqual([]);
    // without the file system it can; its row was away while the export ran
    await user.click(dialog.getByRole("checkbox", { name: SYSTEM }));
    await user.click(dialog.getByRole("button", { name: "Export" }));
    expect(dialog.queryByRole("alert")).toBeNull();
    expect(await exported(dialog, /^Exported \d+ files/)).toBeInTheDocument();
  }, 900_000);

  it("has the letters of the drives there are", async () => {
    const { row } = await exporting({ card: "none" });
    expect(row).toHaveAccessibleName(expect.stringContaining("File system (C: and Z:)") as string);
  });

  it("is given no number until the drives' lists say what came with the phone", async () => {
    let give: (() => void) | undefined;
    const held = new Promise<void>((ok) => {
      give = ok;
    });
    const { user, dialog, sum, words } = await exporting({}, (core) => {
      const read = core.fileBytes;
      if (read)
        core.fileBytes = async (key, id) => {
          if (id.startsWith("drive-")) await held;
          return read(key, id);
        };
    });
    expect(words()).toMatch(/^File system \(C:, E: and Z:\)\d+ · [\d.]+ MB$/);
    await user.click(dialog.getByRole("switch", { name: "Include pre-built content" }));
    expect(words()).toBe("File system (C: and E:)");
    expect(sum()).toBeNull();
    give?.();
    await waitFor(() => {
      expect(words()).toMatch(/^File system \(C: and E:\)\d+ · /);
    });
    expect(sum()).not.toBeNull();
  });

  it("is what is left beside the card where the phone's own memory can't be read", async () => {
    const { dialog, row } = await exporting({ phoneFiles: "unread" });
    expect(row).toHaveAccessibleName(expect.stringContaining("File system (E: and Z:)") as string);
    expect(dialog.getByRole("alert")).toHaveTextContent(
      "Of the phone's files, only the built-in ones and those on its memory card can be exported. This phone's memory can't be read.",
    );
  });
});

describe("The lists such a phone keeps in its files", () => {
  const card = "There is no SIM card in the phone. This is what the phone itself keeps.";

  it("are shown with its files, nothing read over the cable, and read again with them", async () => {
    const { h, user } = await section();
    const cable = vi.spyOn(h.core, "readPersonal");
    const again = vi.spyOn(h.core, "refreshFiles");
    // how many there are is known before the list is opened
    await open(user, /^Contacts ?13$/);
    const contacts = within(await within(region()).findByRole("list", { name: "Contacts" }));
    // the SIM card's among them
    expect(contacts.getAllByRole("listitem")).toHaveLength(13);
    expect(within(region()).queryByRole("note")).toBeNull();
    const refresh = within(region()).getByRole("button", { name: "Refresh" });
    expect(refresh).toHaveAccessibleDescription(/\d\d:\d\d/);
    await user.click(refresh);
    expect(again).toHaveBeenCalledExactlyOnceWith("");
    const save = vi.spyOn(h.core, "saveFiles");
    await user.click(within(region()).getByRole("button", { name: "Save all" }));
    await waitFor(() => {
      expect(save).toHaveBeenCalledTimes(1);
    });
    expect(save.mock.calls[0]?.[2]?.found.contacts).toHaveLength(13);
    expect(cable).not.toHaveBeenCalled();
  });

  it("have the calls too, with no word of a SIM card that is not in, as it keeps none", async () => {
    const { user } = await section({ personal: "short" });
    await open(user, /^Calls ?6$/);
    const calls = within(await within(region()).findByRole("list", { name: "Calls" }));
    expect(calls.getAllByRole("listitem")).toHaveLength(6);
    expect(within(region()).queryByRole("note")).toBeNull();
  });

  it("have the calendar too, with what these phones say of a repeat and an alarm", async () => {
    const { user } = await section({ personal: "short" });
    await open(user, /^Calendar ?8$/);
    const calendar = within(await within(region()).findByRole("region", { name: "Calendar" }));
    const entries = calendar.getAllByRole("listitem").map((e) => e.textContent);
    expect(entries[0]).toContain("Anniversary · 11 Dec 2002 · Alarm at 08:00");
    expect(entries[1]).toContain("Every week until 29 Mar 2005, not on 28 Dec 2004 · Alarm 1 h before");
    for (const other of ["To-do", "Notes"]) {
      expect(within(region()).getByRole("region", { name: other })).toBeInTheDocument();
    }
    // the SIM card keeps none of it
    expect(within(region()).queryByRole("note")).toBeNull();
  });

  it("have the messages too, by whom they are with, and that no SIM card is in", async () => {
    const { user } = await section({ personal: "short" });
    await open(user, /^Messages/);
    const talks = within(await within(region()).findByRole("list", { name: "Conversations" }));
    expect(talks.getByRole("button", { name: /^Anna Virtanen/ })).toBeInTheDocument();
    expect(within(region()).getByRole("note")).toHaveTextContent(card);
  });

  it("have the multimedia messages among them, with their parts as files", async () => {
    const { user } = await section();
    await open(user, /^Messages/);
    const talks = within(await within(region()).findByRole("list", { name: "Conversations" }));
    await user.click(talks.getByRole("button", { name: /^Anna Virtanen/ }));
    expect(await within(region()).findByText("At the lake")).toBeInTheDocument();
    expect(within(region()).getByText("Birds.amr")).toBeInTheDocument();
  });

  it("say how many entries could not be read", async () => {
    const { user } = await section({ personal: "short" });
    await open(user, /^Contacts/);
    expect((await within(region()).findAllByRole("note")).map((n) => n.textContent)).toEqual([
      card,
      "2 entries could not be read.",
    ]);
  });

  it("say why one can't be read, and are tried again with the files", async () => {
    const { h, user } = await section({ personal: "failed" });
    const again = vi.spyOn(h.core, "refreshFiles");
    await open(user, /^Contacts$/);
    const why = await within(region()).findByRole("alert");
    expect(why).toHaveTextContent("This list can't be read from the phone's memory.");
    await user.click(within(why).getByRole("button", { name: "Try again" }));
    expect(again).toHaveBeenCalledExactlyOnceWith("");
  });

  it("go into an export, each with how many there are, and not where they can't be read", async () => {
    const { h, user } = await section({ personal: "short" });
    const out = vi.spyOn(h.core, "exportFiles");
    const cable = vi.spyOn(h.core, "readPersonal");
    act(() => {
      h.store.getState().showExport("");
    });
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    const row = await dialog.findByRole("checkbox", { name: /^Contacts/ });
    expect(row).toBeChecked();
    // the lists alone: the hundreds of files beside them take seconds
    await user.click(dialog.getByRole("checkbox", { name: /^File system/ }));
    await user.click(dialog.getByRole("button", { name: "Export" }));
    const noSim = /There is no SIM card in the phone, so what the card keeps/;
    expect(await exported(dialog, noSim)).toBeInTheDocument();
    expect(out.mock.calls[0]?.[1].personal).toMatchObject({ no_sim: "out", lost: 2 });
    expect(out.mock.calls[0]?.[1].personal?.found.contacts).toHaveLength(11);
    expect(out.mock.calls[0]?.[1].personal?.found.calls).toHaveLength(6);
    expect(out.mock.calls[0]?.[1].personal?.found.calendar?.notes).toHaveLength(1);
    expect(cable).not.toHaveBeenCalled();
  });

  it("are left out of an export where they can't be read", async () => {
    const { h, user } = await section({ personal: "failed" });
    const out = vi.spyOn(h.core, "exportFiles");
    act(() => {
      h.store.getState().showExport("");
    });
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    expect(await dialog.findByRole("checkbox", { name: /^Contacts/ })).toBeDisabled();
    expect(dialog.getAllByText("Can't be read")).toHaveLength(4);
    await user.click(dialog.getByRole("checkbox", { name: /^File system/ }));
    await user.click(dialog.getByRole("button", { name: "Export" }));
    expect(await exported(dialog, /^Exported \d+ files/)).toBeInTheDocument();
    for (const list of ["Contacts", "Text messages", "Calendar, to-do list and notes", "Calls"])
      expect(dialog.getByText(`${list} could not be read.`)).toBeInTheDocument();
    // the README names them too
    expect(out.mock.calls[0]?.[1].personal).toEqual({
      found: { contacts: null, messages: null, calendar: null, calls: null },
      lost: 0,
      unread: ["contacts", "messages", "calendar", "calls"],
    });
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

  it("are said not to be added while the card is being changed", async () => {
    let done: () => void = () => undefined;
    const { h, user } = await section();
    const put = vi.spyOn(h.core, "cardAdd").mockImplementation(
      () =>
        new Promise((resolve) => {
          done = () => {
            resolve([]);
          };
        }),
    );
    const drop = (content: File[]) => {
      act(() => {
        h.store.getState().dropFiles({ content, firmware: [], skins: [] });
      });
    };
    drop([game]);
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    await waitFor(() => {
      expect(put).toHaveBeenCalledTimes(1);
    });
    expect(words(h)).toEqual({
      kind: "power-on",
      title: "The memory card is being changed",
      lines: ["Drop again once the phone runs"],
    });
    drop([photo]);
    expect(await screen.findByText("Lake.jpg was not added")).toBeInTheDocument();
    expect(screen.getByText("The memory card is being changed. Add it again once the phone runs.")).toBeInTheDocument();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    drop([photo, game]);
    expect(await screen.findByText("2 files were not added")).toBeInTheDocument();
    act(() => {
      done();
    });
    await waitFor(() => {
      expect(h.store.getState().cardBusy).toBe(false);
    });
    expect(put).toHaveBeenCalledTimes(1);
    drop([photo]);
    expect(await screen.findByRole("button", { name: "Switch off and add" })).toBeInTheDocument();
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

describe("Such a phone with a link that takes content, none into its folders", () => {
  /** The phone's face has a way in, as an Inbox over infrared is. */
  async function linked() {
    const install = vi.fn<NonNullable<Core["install"]>>();
    const { h, user } = await section({ queue: true }, (core) => {
      core.install = install;
    });
    const { phone, content } = h.store.getState();
    if (phone === null) throw new Error("no phone");
    const abilities = { ...phone.face.abilities, content: true };
    const face = { ...phone.face, abilities, send_ways: [{ via: "infrared" as const, before: [] }] };
    act(() => {
      h.store.setState({ phone: { ...phone, face }, content: { ...content, available: true } });
    });
    return { h, user, install };
  }
  const drop = (h: Harness, files: File[]) => {
    act(() => {
      h.store.getState().dropFiles({ content: files, firmware: [], skins: [] });
    });
  };

  it("installs over the link with the phone running, and adds files to its card", async () => {
    const { h, user, install } = await linked();
    const items = itemsFor("menubar", { s: h.store.getState(), full: false, narrow: false, links: { site: null } })
      .flatMap((g) => g.items)
      .filter((i) => ["install", "queue", "add-files"].includes(i.id));
    expect(items.map((i) => i.words)).toEqual(["Install content…", "Install queue", "Add files…"]);
    act(() => {
      h.store.getState().installFiles([game]);
    });
    expect(install).toHaveBeenCalledWith([game], undefined);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    const put = vi.spyOn(h.core, "cardAdd");
    await user.upload(input(), [photo]);
    await user.click(await screen.findByRole("button", { name: "Switch off and add" }));
    await waitFor(() => {
      expect(put).toHaveBeenCalledWith(h.store.getState().phone?.key, null, [photo]);
    });
    expect(install).toHaveBeenCalledTimes(1);
  });

  it("has both in its Actions", async () => {
    const { h } = await linked();
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    expect(await screen.findByRole("button", { name: "Install content…" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add files…" })).toBeInTheDocument();
  });

  it("takes a drop over the link, and into a folder of its card on the card", async () => {
    const { h, install } = await linked();
    const own: PhoneFolder = {
      folder: ["Phone memory", "Images"],
      held: { path: ["Nokia", "Images"], words: "Phone memory › Images" },
    };
    const sounds: PhoneFolder = {
      folder: ["Memory card", "Sound clips"],
      held: { path: ["Sounds"], words: "Memory card › Sound clips", card: true },
    };
    const title = (folder: PhoneFolder | null) => dropWords(h.store.getState(), "unknown", folder).title;
    expect(title(null)).toBe("Drop to put on the phone");
    expect(title(own)).toBe("Drop to put on the phone");
    expect(title(sounds)).toBe("Drop to put into Memory card › Sound clips");
    drop(h, [game]);
    expect(install).toHaveBeenCalledWith([game], undefined);
  });
});

describe("The same phone, stopped", () => {
  it("has its host put what is dropped on a folder of its card there over a link that shows its drives", async () => {
    const into = vi.fn();
    const { h } = await section({ desktop: true, queue: true, drives: true }, (core) => {
      core.dropInto = into;
    });
    expect(into).not.toHaveBeenCalledWith(null, true);
    act(() => {
      h.store.getState().goFiles("", { at: "folder", path: ["Memory card (E:)", "Sounds"] });
    });
    // never as what waits for the phone to be switched off
    await waitFor(() => {
      expect(into.mock.lastCall).toMatchObject([{ held: { path: ["Sounds"] } }, false]);
    });
  });

  it("says that Bluetooth installs an app better, on a phone whose apps from the card may lack their names", async () => {
    const { h, user } = await section({ cardApps: true });
    act(() => {
      h.store.setState({ content: { ...h.store.getState().content, available: true } });
    });
    const pick = vi.spyOn(h.store.getState(), "pick");
    const better = "Installing over Bluetooth works better on this phone.";
    const added = async (file: File) => {
      await user.upload(input(), [file]);
      const ask = await screen.findByRole("alertdialog", { name: "Switch the phone off to add to its card?" });
      await user.click(within(ask).getByRole("button", { name: "Switch off and add" }));
      await within(region()).findByText(new RegExp(`^${file.name} is on the memory card`));
      await waitFor(() => {
        expect(h.store.getState().phone?.state).toBe("running");
      });
    };
    await within(region()).findByRole("group", { name: "Kinds" });
    // a picture has nothing to install
    await added(photo);
    expect(within(region()).queryByText(better)).toBeNull();
    await added(game);
    expect(within(region()).getByText(better)).toBeInTheDocument();
    expect(
      within(region()).getByText("If the menu shows a number instead of the app's name, restart the phone."),
    ).toBeInTheDocument();
    await user.click(within(region()).getByRole("button", { name: "Install content…" }));
    expect(pick).toHaveBeenCalledWith("content");
  });

  it("shows the lists in its files too", async () => {
    const h = await started({ tickMs: 20, card: "songs", cardOnly: true });
    renderIn(h, <App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Actions for Everyday phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Phone content…" }));
    await user.click(await screen.findByRole("button", { name: /^Contacts ?13$/ }));
    expect(within(await screen.findByRole("list", { name: "Contacts" })).getAllByRole("listitem")).toHaveLength(13);
    expect(screen.queryByText(/^Start the phone/)).toBeNull();
  });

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

  it("is read anew where its card is taken out or put back in", async () => {
    const h = await started({ tickMs: 20, card: "songs", cardOnly: true });
    renderIn(h, <App />);
    const user = userEvent.setup();
    const opened = vi.fn(h.core.openFiles);
    h.core.openFiles = opened;
    await user.click(await screen.findByRole("button", { name: "Actions for Everyday phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Phone content…" }));
    await user.click(await screen.findByRole("button", { name: /^All files/ }));
    const card = () => screen.queryByRole("button", { name: /^Memory card/ });
    await waitFor(() => {
      expect(card()).not.toBeNull();
    });
    expect(opened).toHaveBeenCalledTimes(1);
    await act(() => h.store.getState().takeOutCard("phone:everyday", true));
    expect(opened).toHaveBeenCalledTimes(2);
    await waitFor(() => {
      expect(card()).toBeNull();
    });
    await act(() => h.store.getState().insertCard("phone:everyday", { from: "out", files: [] }, false));
    expect(opened).toHaveBeenCalledTimes(3);
    await waitFor(() => {
      expect(card()).not.toBeNull();
    });
  });
});

describe("All files of a phone with drives", () => {
  const rows = () => within(region()).getAllByRole("listitem");
  const names = () => rows().map((r) => r.getAttribute("data-folder") ?? r.getAttribute("aria-label"));
  const into = async (user: User, ...folders: string[]) => {
    for (const name of folders) {
      await waitFor(() => {
        expect(names()).toContain(name);
      });
      const row = rows().find((r) => r.getAttribute("data-folder") === name);
      if (row === undefined) throw new Error(`no ${name}`);
      // the row, not its Delete… beside it
      const open = within(row).getAllByRole("button")[0];
      if (open === undefined) throw new Error(`${name} doesn't open`);
      await user.click(open);
    }
  };

  it("begins with them, and shows the system's folders and files by their own names", async () => {
    const { user } = await section();
    await open(user, /^All files/);
    await waitFor(() => {
      expect(names()).toEqual(["Phone memory (C:)", "Memory card (E:)", "Built-in files (Z:)"]);
    });
    await into(user, "Phone memory (C:)", "System");
    expect(names()).toEqual(["Apps", "Data", "Mail", "Temp", "Themes"]);
    expect(within(region()).getByText("Phone memory (C:)")).toBeInTheDocument();
    await into(user, "Data");
    expect(names()).toContain("Contacts.cdb");
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
    expect(within(region()).queryByText(KEPT)).toBeNull();
    expect(within(region()).getByRole("heading", { name: "Data" })).toBeInTheDocument();
    expect(within(region()).getByText("Phone memory (C:) › System")).toBeInTheDocument();
  });

  it("has the drives at once, and their files when the lists are there", async () => {
    let give: (() => void) | undefined;
    const held = new Promise<void>((ok) => {
      give = ok;
    });
    const { user } = await section({}, (core) => {
      const read = core.fileBytes;
      if (read)
        core.fileBytes = async (key, id) => {
          if (id.startsWith("drive-")) await held;
          return read(key, id);
        };
    });
    await open(user, /^All files/);
    await waitFor(() => {
      expect(names()).toEqual(["Phone memory (C:)", "Memory card (E:)", "Built-in files (Z:)"]);
    });
    expect(rows()[2]).toHaveTextContent(/\d+ files/);
    expect(within(region()).queryByRole("button", { name: /^Save all/ })).toBeNull();
    await into(user, "Built-in files (Z:)");
    expect(within(region()).queryAllByRole("listitem")).toEqual([]);
    expect(within(region()).getByRole("heading", { name: "Built-in files (Z:)" })).toBeInTheDocument();
    give?.();
    await waitFor(() => {
      expect(names()).toEqual(["Nokia", "System"]);
    });
    expect(within(region()).getByRole("button", { name: /^Save all/ })).toBeEnabled();
  });

  it("offers Add files… where files go onto the card", async () => {
    const { user } = await section();
    await open(user, /^All files/);
    expect(add()).toBeEnabled();
    await into(user, "Memory card (E:)", "Sounds");
    expect(add()).toBeEnabled();
    await back(user);
    await back(user);
    for (const own of ["Phone memory (C:)", "Built-in files (Z:)"]) {
      await into(user, own);
      expect(within(region()).queryByRole("button", { name: "Add files…" })).toBeNull();
      await into(user, "System");
      expect(within(region()).queryByRole("button", { name: "Add files…" })).toBeNull();
      await back(user);
      await back(user);
    }
  });

  it("asks for a drive's list when All files is opened, and again only when it is another", async () => {
    const asked: string[] = [];
    const { h, user } = await section({}, (core) => {
      const read = core.fileBytes;
      if (read)
        core.fileBytes = (key, id) => {
          if (id.startsWith("drive-")) asked.push(id);
          return read(key, id);
        };
    });
    await within(region()).findByRole("group", { name: "Kinds" });
    act(() => {
      h.store.getState().refreshFiles("");
    });
    expect(asked).toEqual([]);
    await open(user, /^All files/);
    await into(user, "Built-in files (Z:)");
    expect(asked).toHaveLength(3);
    act(() => {
      h.store.getState().refreshFiles("");
    });
    await into(user, "System");
    expect(asked).toHaveLength(3);
  });

  it("saves a system file as it is, and a folder's all", async () => {
    const { h, user } = await section();
    const save = vi.spyOn(h.core, "saveFiles");
    await open(user, /^All files/);
    await into(user, "Built-in files (Z:)", "System", "Apps", "Camera");
    await user.click(await within(region()).findByRole("button", { name: "Save: Camera.app" }));
    await waitFor(() => {
      expect(save).toHaveBeenLastCalledWith("", ["@built_in/System/Apps/Camera/Camera.app"], undefined);
    });
    expect(await within(region()).findByRole("button", { name: "Save again: Camera.app" })).toBeInTheDocument();
    await back(user);
    await user.click(await within(region()).findByRole("button", { name: /^Save all/ }));
    await waitFor(() => {
      expect(save).toHaveBeenLastCalledWith(
        "",
        [
          "Calendar/Calendar.aif",
          "Calendar/Calendar.app",
          "Calendar/Calendar.rsc",
          "Camera/Camera.aif",
          "Camera/Camera.app",
        ].map((f) => `@built_in/System/Apps/${f}`),
        undefined,
      );
    });
  });

  it("opens a system file with its facts, and nothing of what is in it", async () => {
    const { h, user } = await section();
    act(() => {
      h.store.getState().setDevDetails(true);
    });
    const read = vi.spyOn(h.core, "fileBytes");
    await open(user, /^All files/);
    await into(user, "Phone memory (C:)", "System", "Data");
    read.mockClear();
    await user.click(within(region()).getByRole("button", { name: /^Contacts\.cdb/ }));
    const dialog = within(await screen.findByRole("dialog", { name: "Contacts.cdb" }));
    expect(dialog.getByText("Phone memory (C:) › System › Data")).toBeInTheDocument();
    expect(dialog.queryByRole("button", { name: /hex/ })).toBeNull();
    expect(read).not.toHaveBeenCalled();
  });

  it("finds a file through all of them, and draws a long list in parts", async () => {
    const { user } = await section();
    await open(user, /^All files/);
    await into(user, "Built-in files (Z:)", "System", "Libs");
    expect(rows()).toHaveLength(200);
    expect(within(region()).getByText("200 of 460 files shown")).toBeInTheDocument();
    await user.click(within(region()).getByRole("button", { name: "Show more" }));
    expect(rows()).toHaveLength(400);
    await user.click(within(region()).getByRole("button", { name: "Show more" }));
    expect(rows()).toHaveLength(460);
    expect(within(region()).queryByRole("button", { name: "Show more" })).toBeNull();
    for (let i = 0; i < 3; i++) await back(user);
    await user.type(within(region()).getByRole("searchbox"), "cal");
    await waitFor(() => {
      expect(names()).toEqual(["Calendar", "Calendar.aif", "Calendar.app", "Calendar.rsc"]);
    });
    // where each is on a line of its own, and no kind for what has none
    expect(rows()[1]?.textContent).toBe("Calendar.aifZ: › System › Apps › CalendarPre-built5.1 KB");
  });

  it("leaves the built-in drive out with the pre-built content", async () => {
    const { user } = await section();
    await open(user, /^All files/);
    await into(user, "Built-in files (Z:)");
    expect(within(region()).getByText(/^Built into the phone\./)).toBeInTheDocument();
    await back(user);
    await user.click(within(region()).getByRole("button", { name: /^Sort/ }));
    await user.click(await screen.findByRole("menuitemcheckbox", { name: "Show pre-built content" }));
    await waitFor(() => {
      expect(names()).toEqual(["Phone memory (C:)", "Memory card (E:)"]);
    });
  });

  it("deletes a card's file from its drive, and offers it for none of the card's system files", async () => {
    const { h, user } = await section();
    const del = vi.spyOn(h.core, "cardDelete");
    await open(user, /^All files/);
    await into(user, "Memory card (E:)", "System", "Data");
    expect(names()).toEqual(["Backup.dat"]);
    expect(within(region()).queryByRole("button", { name: /^Delete…/ })).toBeNull();
    await back(user);
    await back(user);
    await into(user, "Sounds");
    await user.click(within(region()).getByRole("button", { name: "Delete…: Song.mp3" }));
    const ask = within(await screen.findByRole("alertdialog"));
    await user.click(ask.getByRole("button", { name: /delete/i }));
    await waitFor(() => {
      expect(del).toHaveBeenCalledTimes(1);
    });
    expect(del.mock.calls[0]?.[1][0]?.held).toMatchObject({ folder: ["Sounds"], name: "Song.mp3", card: true });
  });
});
