// SPDX-License-Identifier: MPL-2.0
// The running phone's contacts, messages, calendar and calls on the demo core: read as they are opened, shown, saved and
// exported.

import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import type { MockOptions } from "../../core/mock";
import { runningPhone } from "../../test/app";
import { renderIn, started } from "../../test/harness";
import { loadFilesSection } from ".";

// the section's code loaded before the first test, on the host's time: a loaded host takes longer over it than a test
// waits for what it opens
beforeAll(async () => {
  await loadFilesSection();
});

const region = () => screen.getByRole("region", { name: "Phone content" });

/** The running phone's section open at a list. */
async function at(list: string | null, mock: MockOptions = {}) {
  const h = await runningPhone("phone:everyday", { mock: { tickMs: 20, ...mock } });
  const asked = vi.spyOn(h.core, "readPersonal");
  const user = userEvent.setup();
  act(() => {
    h.store.getState().setMenu(true, "files");
  });
  if (list !== null) await user.click(await screen.findByRole("button", { name: new RegExp(`^${list}`) }));
  return { h, user, asked };
}

describe("a list of personal data", () => {
  it("is read as it is opened, once, shown with when, and read again on request", async () => {
    const { user, asked } = await at("Contacts", { still: true });
    const contacts = within(await within(region()).findByRole("list", { name: "Contacts" }));
    expect(asked).toHaveBeenCalledExactlyOnceWith(["contacts"]);
    expect(contacts.getAllByRole("listitem")).toHaveLength(13);
    expect(within(region()).getByRole("button", { name: "Refresh" })).toHaveAttribute(
      "aria-description",
      expect.stringMatching(/^Last read \d\d:\d\d$/),
    );
    await user.type(within(region()).getByRole("searchbox", { name: "Find a contact" }), "0102");
    await user.click(await within(region()).findByRole("button", { name: /^Anna Virtanen/ }));
    const card = within(await screen.findByRole("dialog", { name: "Anna Virtanen" }));
    for (const words of ["Mobile", "+15550102", "anna@example.com", "Family", "Phone"])
      expect(card.getByText(words)).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.click(await within(region()).findByRole("button", { name: "Back to Phone content" }));
    await user.click(await within(region()).findByRole("button", { name: /^Contacts ?13$/ }));
    expect(asked).toHaveBeenCalledTimes(1);
    await user.click(await within(region()).findByRole("button", { name: "Refresh" }));
    expect(asked).toHaveBeenCalledTimes(2);
  });

  it("says how far its read is, that the phone runs slower, and stops", async () => {
    const { user } = await at("Contacts", { personal: "held" });
    expect(await within(region()).findByText(/^\d+ of 340 contacts/)).toBeInTheDocument();
    expect(within(region()).getByText("The phone runs slower while it is read.")).toBeInTheDocument();
    await user.click(within(region()).getByRole("button", { name: "Cancel" }));
    expect(await within(region()).findByText("Reading was cancelled.")).toBeInTheDocument();
    expect(within(region()).getByRole("button", { name: "Read" })).toBeInTheDocument();
  });

  it("says why it cannot be read, and tries again only when asked", async () => {
    const { user, asked } = await at("Calls", { personal: "failed", still: true });
    expect(await within(region()).findByRole("alert")).toHaveTextContent("The phone didn't answer. It may be busy.");
    expect(asked).toHaveBeenCalledTimes(1);
    await user.click(within(region()).getByRole("button", { name: "Try again" }));
    expect(asked).toHaveBeenCalledTimes(2);
  });

  it("is read anew where the phone went back to a snapshot or restarted while it is open", async () => {
    const { h, asked } = await at("Contacts", { still: true });
    await within(region()).findByRole("list", { name: "Contacts" });
    expect(asked).toHaveBeenCalledTimes(1);
    act(() => {
      h.store.getState().forgetPersonal();
    });
    expect(asked).toHaveBeenCalledTimes(2);
    expect(await within(region()).findByRole("list", { name: "Contacts" })).toBeInTheDocument();
  });

  it("says that a paused phone is read once it goes on", async () => {
    const { h } = await at("Contacts", { personal: "held" });
    expect(await within(region()).findByText(/^\d+ of 340 contacts/)).toBeInTheDocument();
    act(() => {
      h.store.getState().phoneCommand({ cmd: "pause" });
    });
    expect(await within(region()).findByText("The phone is paused: it is read once it goes on.")).toBeInTheDocument();
    expect(within(region()).getByRole("button", { name: "Cancel" })).toBeInTheDocument();
  });

  it("says what is missing of it, and that there is nothing where there is nothing", async () => {
    await at("Contacts", { personal: "short", still: true });
    expect(await within(region()).findByText(/^The SIM card's PIN has not been given\./)).toBeInTheDocument();
    expect(within(region()).getByText("2 entries could not be read.")).toBeInTheDocument();
  });
});

describe("the messages", () => {
  it("are conversations, the multimedia messages among the texts, each part previewed and the message saved whole", async () => {
    const { h, user, asked } = await at("Messages", { still: true });
    const talks = within(await within(region()).findByRole("list", { name: "Conversations" }));
    expect(asked).toHaveBeenCalledExactlyOnceWith(["messages", "contacts"]);
    await user.click(await talks.findByRole("button", { name: /^Anna Virtanen/ }));
    const said = within(await within(region()).findByRole("list", { name: "Messages" }));
    expect(said.getByText(/^The boat is in the harbour until Monday.*Tell Mikko to call me\.$/)).toBeInTheDocument();
    expect(said.getByText("The water is warm enough to swim. Come and see!")).toBeInTheDocument();
    await user.click(said.getByRole("button", { name: "Open Lake.jpg" }));
    expect(await screen.findByRole("dialog", { name: "Lake.jpg" })).toHaveTextContent("1 of 2");
    await user.keyboard("{Escape}");
    const save = vi.spyOn(h.core, "saveFiles");
    await user.click(said.getByRole("button", { name: "Save: this message" }));
    expect(save).toHaveBeenLastCalledWith("", ["m0"], undefined);
    expect(await said.findByRole("button", { name: "Save again: this message" })).toBeInTheDocument();
    // the conversation whole: its texts, with the contacts for the name, and its multimedia message
    await user.click(within(region()).getByRole("button", { name: "Save" }));
    const [, ids, personal] = save.mock.lastCall ?? [];
    expect(ids).toEqual(["m0"]);
    expect(personal?.found.messages).toHaveLength(6);
    expect(personal?.found.contacts).toHaveLength(13);
    await waitFor(() => {
      expect(h.deps.saved).toHaveLength(2);
    });
  });

  it("say what one that is no text can be, short in the list of them and whole where it is opened", async () => {
    const { user } = await at("Messages", { still: true });
    const talks = within(await within(region()).findByRole("list", { name: "Conversations" }));
    const talk = await talks.findByRole("button", { name: /15550199/ });
    expect(talk).toHaveTextContent("Data, not text");
    await user.click(talk);
    const said = within(await within(region()).findByRole("list", { name: "Messages" }));
    expect(said.getByText("Data, not text: settings, a tone, a logo or a card.")).toBeInTheDocument();
  });

  it("have the tick of a saved one only where all of it was saved", async () => {
    const { h, user } = await at("Messages", { still: true });
    const save = vi.spyOn(h.core, "saveFiles");
    const none = { key: "", name: "", files: 0, bytes: 0 };
    const why = "the phone is still writing it";
    save.mockResolvedValueOnce({ ...none, left_out: [{ name: "message.txt", why }], missed: ["m0"] });
    const talks = within(await within(region()).findByRole("list", { name: "Conversations" }));
    await user.click(await talks.findByRole("button", { name: /^Anna Virtanen/ }));
    const said = within(await within(region()).findByRole("list", { name: "Messages" }));
    await user.click(said.getByRole("button", { name: "Save: this message" }));
    await waitFor(() => {
      expect(h.store.getState().filesSaid).toMatchObject({ text: "message.txt was not saved", left: true });
    });
    expect(said.getByRole("button", { name: "Save: this message" })).toBeInTheDocument();
    // two together, whose files have the same names: the one that is there whole has it
    save.mockResolvedValueOnce({ ...none, files: 2, left_out: [{ name: "message.txt", why }], missed: ["m1"] });
    await act(() => h.store.getState().saveFiles("", ["m0", "m1"]));
    expect(await said.findByRole("button", { name: "Save again: this message" })).toBeInTheDocument();
    const saved = [...(h.store.getState().phoneFiles[""]?.saved ?? [])];
    expect(saved.map((m) => m.split(" ")[0])).toEqual(["m0"]);
  });

  const filter = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(within(region()).getByRole("button", { name: "Filter" }));
    await user.click(await screen.findByRole("menuitemcheckbox", { name: "Show pre-built content" }));
  };
  const foot = () => region().querySelector("[data-save-personal]")?.parentElement?.textContent ?? "";

  it("have the templates apart, counted apart, and the filter leaves out those that came with the phone", async () => {
    const { h, user } = await at("Messages", { still: true });
    const talks = within(await within(region()).findByRole("list", { name: "Conversations" }));
    expect(talks.queryByText("Templates")).toBeNull();
    expect(within(region()).getByRole("button", { name: /^Templates ?6$/ })).toBeInTheDocument();
    expect(foot()).toMatch(/^14 messages · 6 templates/);
    await filter(user);
    expect(within(region()).queryByRole("button", { name: /^Templates/ })).toBeNull();
    expect(foot()).toMatch(/^14 messages ?Save all$/);
    const save = vi.spyOn(h.core, "saveFiles");
    await user.click(within(region()).getByRole("button", { name: "Save all" }));
    expect(save.mock.lastCall?.[2]?.found.messages?.some((m) => m.template)).toBe(false);
    await user.click(within(region()).getByRole("button", { name: "Back to Phone content" }));
    expect(await within(region()).findByRole("button", { name: /^Messages ?14$/ })).toBeInTheDocument();
  });

  it("are none on a new phone, whose templates are there all the same", async () => {
    const { user } = await at("Messages", { personal: "new", phoneFiles: "own", still: true });
    expect(await within(region()).findByText("No messages yet.")).toBeInTheDocument();
    expect(within(region()).getByRole("button", { name: /^Templates ?6$/ })).toBeInTheDocument();
    await user.click(within(region()).getByRole("button", { name: "Back to Phone content" }));
    expect(await within(region()).findByRole("button", { name: /^Messages ?None$/ })).toBeInTheDocument();
  });

  it("have templates that are a plain list, what came with the phone said once at its head", async () => {
    const { h, user } = await at("Messages", { still: true });
    await user.click(await within(region()).findByRole("button", { name: /^Templates/ }));
    const all = await within(region()).findByRole("list", { name: "Templates" });
    const rows = within(all).getAllByRole("listitem");
    expect(rows).toHaveLength(6);
    expect(rows[0]).toHaveTextContent(/^I'm late\. I'll be there at$/);
    expect(within(all).getAllByRole("img")).toHaveLength(1);
    expect(within(region()).getAllByText("Pre-built")).toHaveLength(1);
    expect(within(all).queryByText(/Not sent|Pre-built/)).toBeNull();
    const save = vi.spyOn(h.core, "saveFiles");
    await user.click(within(region()).getByRole("button", { name: "Save" }));
    expect(save.mock.lastCall?.[2]?.found.messages).toHaveLength(6);
    await filter(user);
    expect(await within(region()).findByText("Only pre-built content is here.")).toBeInTheDocument();
  });

  it("have a person's own template among those that came with the phone, each of which says so", async () => {
    const { user } = await at("Messages", { personal: "own", still: true });
    await user.click(await within(region()).findByRole("button", { name: /^Templates ?7$/ }));
    const all = within(await within(region()).findByRole("list", { name: "Templates" }));
    expect(all.getAllByText("Pre-built")).toHaveLength(5);
    expect(within(region()).getAllByText("Pre-built")).toHaveLength(5);
    await filter(user);
    expect(all.getAllByRole("listitem").map((x) => x.textContent.trim())).toEqual([
      "The boat leaves at",
      "I'm at the lake. Call me on Monday.",
    ]);
  });

  it("of a phone that does not run are its multimedia messages alone", async () => {
    const h = await started({ tickMs: 20, still: true });
    renderIn(h, <App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Actions for Everyday phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Phone content…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Content of Everyday phone" }));
    expect(dialog.queryByRole("button", { name: /^Contacts/ })).toBeNull();
    expect(
      dialog.getByText("Start the phone to include contacts, text messages, calendar and calls."),
    ).toBeInTheDocument();
    await user.click(await dialog.findByRole("button", { name: /^Multimedia messages ?2/ }));
    const talks = within(await dialog.findByRole("list", { name: "Conversations" }));
    expect(talks.getAllByRole("listitem").map((x) => x.textContent)).toEqual([
      expect.stringContaining("At the lake"),
      expect.stringContaining("Multimedia message"),
    ]);
  });
});

describe("Phone content of a phone without a file system", () => {
  it("is its lists alone, and says what else saves what is on it", async () => {
    const { user } = await at(null, { phoneFiles: "none", still: true });
    const kinds = within(await within(region()).findByRole("group", { name: "Kinds" }));
    expect(kinds.getAllByRole("button").map((b) => b.textContent)).toEqual([
      "Contacts",
      "Messages",
      "Calendar",
      "Calls",
    ]);
    const said = /^This phone has no file system, so there are no files to save\. Export phone instance… saves/;
    expect(within(region()).getByText(said)).toBeInTheDocument();
    expect(within(region()).queryByRole("button", { name: "Add files…" })).toBeNull();
    expect(within(region()).queryByRole("alert")).toBeNull();
    await user.click(kinds.getByRole("button", { name: "Contacts" }));
    const contacts = within(await within(region()).findByRole("list", { name: "Contacts" }));
    expect(contacts.getAllByRole("listitem")).toHaveLength(13);
    expect(within(region()).queryByText(said)).toBeNull();
  });

  it("offers the lists it gives a computer alone, and names those that stay on it", async () => {
    const { h, user, asked } = await at(null, { phoneFiles: "contacts", still: true });
    const kinds = within(await within(region()).findByRole("group", { name: "Kinds" }));
    expect(kinds.getAllByRole("button").map((b) => b.textContent)).toEqual(["Contacts"]);
    const stays = "Its messages, calendar and calls stay on the phone: it doesn't give them to a computer.";
    expect(within(region()).getByText(stays)).toBeInTheDocument();
    await user.click(within(region()).getByRole("button", { name: "Export all content…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    const what = within(await dialog.findByRole("group", { name: "What to export" }));
    expect(what.getAllByRole("checkbox")).toHaveLength(1);
    expect(what.getByRole("checkbox", { name: "Contacts" })).toBeChecked();
    expect(what.getByText(stays)).toBeInTheDocument();
    const work = vi.spyOn(h.core, "exportFiles");
    await user.click(dialog.getByRole("button", { name: "Export" }));
    expect(asked).toHaveBeenCalledExactlyOnceWith(["contacts"]);
    expect(await dialog.findByText(/^Exported \d+ files?/)).toBeInTheDocument();
    expect(work.mock.calls[0]?.[1].personal?.found).toMatchObject({ messages: null, calendar: null, calls: null });
  });

  it("is in the menu and in Actions as any phone's, with nothing to install", async () => {
    const { h } = await at(null, { phoneFiles: "none", still: true });
    expect(await screen.findByRole("button", { name: "Phone content" })).toBeInTheDocument();
    act(() => {
      h.store.getState().setMenu(true, "actions");
    });
    const group = within(await screen.findByRole("region", { name: "Phone content" }));
    expect(group.getAllByRole("button").map((b) => b.textContent)).toEqual(["Export all content…", "Phone content"]);
  });
});

describe("Export all content… of a running phone", () => {
  const open = async (mock: MockOptions) => {
    const r = await at(null, mock);
    await r.user.click(await within(region()).findByRole("button", { name: "Export all content…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Export all content" }));
    /** Clicks Export once the phone's files are listed: until then it is disabled. */
    const start = async () => {
      const button = await dialog.findByRole("button", { name: "Export" });
      await waitFor(() => {
        expect(button).toBeEnabled();
      });
      await r.user.click(button);
    };
    return { ...r, dialog, start };
  };

  it("reads the lists ticked first, then writes them with the files", async () => {
    const { h, user, asked, dialog, start } = await open({ still: true });
    await user.click(await dialog.findByRole("checkbox", { name: "Calls" }));
    const work = vi.spyOn(h.core, "exportFiles");
    await start();
    expect(asked).toHaveBeenCalledExactlyOnceWith(["contacts", "messages", "calendar"]);
    expect(await dialog.findByText(/^Exported \d+ files/)).toBeInTheDocument();
    const what = work.mock.calls[0]?.[1];
    expect(what?.groups).toContain("messages");
    expect(what?.personal?.found).toMatchObject({ calls: null });
    expect(what?.personal?.found.contacts).toHaveLength(13);
  });

  it("has the lists alone where the phone has no file system, and writes them", async () => {
    const { h, asked, dialog, start } = await open({ phoneFiles: "none", still: true });
    const what = within(await dialog.findByRole("group", { name: "What to export" }));
    expect(what.getAllByRole("checkbox")).toHaveLength(4);
    for (const name of ["Contacts", "Text messages", "Calendar, to-do list and notes", "Calls"])
      expect(what.getByRole("checkbox", { name })).toBeChecked();
    const work = vi.spyOn(h.core, "exportFiles");
    await start();
    expect(asked).toHaveBeenCalledExactlyOnceWith(["contacts", "messages", "calendar", "calls"]);
    expect(await dialog.findByText(/^Exported \d+ files/)).toBeInTheDocument();
    expect(work.mock.calls[0]?.[1].groups).toEqual([]);
    expect(h.deps.saved).toHaveLength(1);
  });

  it("says at its end what of the lists is not in it", async () => {
    const { h, dialog, start } = await open({ personal: "short", still: true });
    const work = vi.spyOn(h.core, "exportFiles");
    await start();
    expect(await dialog.findByText(/^Exported \d+ files/)).toBeInTheDocument();
    // two of the contacts could not be read
    expect(work.mock.calls[0]?.[1].personal?.unread).toEqual(["contacts"]);
    expect(
      dialog.getByText("The SIM card's PIN has not been given, so what the card keeps is not in the export."),
    ).toBeInTheDocument();
  });

  it("says whether the SIM card's contacts stay on the phone or could not be read", async () => {
    const stays =
      "This phone doesn't share the contacts on its SIM card with a computer, so they aren't in the export.";
    const unread = "The SIM card could not be read, so what the card keeps is not in the export.";
    for (const [mock, said, not] of [
      [{ phoneFiles: "contacts" }, stays, unread],
      [{ phoneFiles: "contacts", personal: "nosim" }, unread, stays],
      [{ personal: "nosim" }, unread, stays],
    ] as const) {
      const { dialog, start } = await open({ ...mock, still: true });
      await start();
      expect(await dialog.findByText(/^Exported \d+ files?/)).toBeInTheDocument();
      expect(dialog.getByText(said)).toBeInTheDocument();
      expect(dialog.queryByText(not)).toBeNull();
      cleanup();
    }
  });

  it("is a checklist while the phone is read, and Stop ends it with nothing written", async () => {
    const { h, user, dialog, start } = await open({ personal: "held" });
    await start();
    const list = within(await dialog.findByRole("list", { name: "Reading the phone" }));
    expect(list.getAllByRole("listitem").map((x) => x.textContent.replace(/\d.*$/, "").trim())).toEqual([
      "Contacts",
      "Text messages",
      "Calendar, to-do list and notes",
      "Calls",
      "Files",
    ]);
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(await dialog.findByRole("button", { name: "Export" })).toBeEnabled();
    expect(h.deps.saved).toEqual([]);
  });

  it("says which list could not be read, and writes nothing half", async () => {
    const { h, dialog, start } = await open({ personal: "failed", still: true });
    await start();
    expect(await dialog.findByRole("alert")).toHaveTextContent(
      "Contacts could not be read. The phone didn't answer. It may be busy. Try again, or untick what can't be read.",
    );
    expect(h.deps.saved).toEqual([]);
  });
});
