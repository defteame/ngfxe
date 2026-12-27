// SPDX-License-Identifier: MPL-2.0
// *Synchronisation…* on the demo core: the lists of the operator's Sync service with their true counts, long ones cut
// to their first rows, files added and all of it saved, and the line on how the phone's synchronisation goes.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { DemoCore } from "../../core/mock";
import type { Contact, SyncKept } from "../../core/types";
import type { Harness } from "../../test/harness";
import { runningPhone } from "../../test/app";
import { SYNC_EMPTY } from "../../model/messages/sync";

const contact = (location: number, name: string): Contact => ({
  keeper: "phone",
  location,
  name,
  numbers: [{ kind: "mobile", number: `+1555${String(location).padStart(4, "0")}` }],
  emails: [],
  addresses: [],
  urls: [],
  chats: [],
  notes: [],
  group: "",
});

const FILE = { name: "contacts.vcf", data_url: "data:text/vcard;base64,QkVHSU4=" };

const kept = (contacts: Contact[]): SyncKept => ({
  contacts,
  calendar: {
    events: [],
    todos: [{ location: 1, text: "Buy bread", due: null, priority: "medium", done: false, alarm: null }],
    notes: [],
  },
  files: [FILE],
  unsure: [],
  refused: [],
  deletions: [],
  short: false,
});

const NONE = { added: 0, changed: 0, deleted: 0, sent: 0, refused: 0, deletions: 0 };

async function opened(): Promise<{ h: Harness; core: DemoCore; dialog: HTMLElement }> {
  const h = await runningPhone("dies/ab12-0100/r3/final.nor");
  act(() => {
    h.store.getState().openDialog("sync");
  });
  return { h, core: h.core as DemoCore, dialog: await screen.findByRole("dialog", { name: "Synchronisation" }) };
}

describe("Synchronisation", () => {
  it("opens from the Phone menu, empty, with the settings sent from its own line", async () => {
    const h = await runningPhone("dies/ab12-0100/r3/final.nor");
    const user = userEvent.setup();
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Synchronisation…" }));
    const dialog = await screen.findByRole("dialog", { name: "Synchronisation" });
    expect(within(dialog).getByText(SYNC_EMPTY)).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Add files…" })).toHaveFocus();
    expect(within(dialog).getByRole("button", { name: "Save all" })).toBeDisabled();
    const cmd = vi.spyOn(h.core, "command");
    await user.click(within(dialog).getByRole("button", { name: "send them first" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "settings", what: "sync" });
  });

  it("shows each list under its own count, a long one by its first rows until all are asked for", async () => {
    const { core, dialog } = await opened();
    const user = userEvent.setup();
    const many = Array.from({ length: 240 }, (_, i) => contact(i + 1, `Name ${String(i + 1).padStart(3, "0")}`));
    act(() => {
      core.emitSync({ stage: "none", counts: [], kept: kept(many) });
    });
    const contacts = within(dialog).getByRole("region", { name: "Contacts (240)" });
    expect(within(contacts).getAllByRole("listitem")).toHaveLength(5);
    expect(within(within(dialog).getByRole("region", { name: "To-do (1)" })).getAllByRole("listitem")).toHaveLength(1);
    expect(within(dialog).queryByRole("region", { name: /Calendar/ })).toBeNull();
    await user.click(within(contacts).getByRole("button", { name: "Show all (240)" }));
    expect(within(contacts).getAllByRole("listitem")).toHaveLength(240);
    await user.click(within(contacts).getByRole("button", { name: "Show fewer" }));
    expect(within(contacts).getAllByRole("listitem")).toHaveLength(5);
    // a contact whole: it is in no phone's memory here
    await user.click(within(contacts).getByRole("button", { name: /Name 001/ }));
    const card = await screen.findByRole("dialog", { name: "Name 001" });
    expect(within(card).getByText("+15550001")).toBeInTheDocument();
    expect(within(card).queryByText("Kept in")).toBeNull();
  });

  it("shows the notes of a phone that synchronises them", async () => {
    const { core, dialog } = await opened();
    const some = kept([]);
    const notes = [{ location: 1, text: "The bakery shuts at six" }];
    act(() => {
      core.emitSync({ stage: "none", counts: [], kept: { ...some, calendar: { ...some.calendar, notes } } });
    });
    const part = within(dialog).getByRole("region", { name: "Notes (1)" });
    expect(within(part).getByText("The bakery shuts at six")).toBeInTheDocument();
  });

  it("says how the phone's synchronisation goes, and at its end what changed", async () => {
    const { core, dialog } = await opened();
    const line = within(dialog).getByRole("status");
    expect(line).toBeEmptyDOMElement();
    act(() => {
      core.emitSync({ stage: "running", counts: [{ store: "contacts", ...NONE }], kept: null });
    });
    expect(line).toHaveTextContent("The phone is synchronising its contacts…");
    act(() => {
      core.emitSync({
        stage: "done",
        counts: [{ store: "contacts", ...NONE, added: 2, changed: 1 }],
        kept: kept([contact(1, "Ann"), contact(2, "Bob")]),
      });
    });
    expect(line).toHaveTextContent(/^Synchronised at \d\d:\d\d\. From the phone: 2 contacts added, 1 changed\.$/);
    expect(within(dialog).getByRole("region", { name: "Contacts (2)" })).toBeInTheDocument();
  });

  it("synchronises the phone with the computer, and says how that goes", async () => {
    const { h, core, dialog } = await opened();
    const user = userEvent.setup();
    const [begin, stop] = [vi.fn(), vi.fn()];
    [h.core.synchronise, h.core.stopSynchronise] = [begin, stop];
    const line = within(dialog).getByRole("status");
    expect(within(dialog).getByText(/^First set the phone's clock/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Synchronise over the USB cable" }));
    expect(begin).toHaveBeenCalledOnce();
    act(() => {
      core.emitPcSync({ stage: "running" });
    });
    expect(line).toHaveTextContent("Synchronising over the USB cable…");
    expect(within(dialog).queryByText(/^First set the phone's clock/)).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(stop).toHaveBeenCalledOnce();
    act(() => {
      core.emitPcSync({ stage: "failed", why: "The phone isn't ready." });
    });
    expect(line).toHaveTextContent("The phone isn't ready.");
    expect(within(dialog).getByText(/^First set the phone's clock/)).toBeInTheDocument();
    act(() => {
      core.emitPcSync({ stage: "done" });
      core.emitSync({
        stage: "done",
        counts: [{ store: "contacts", ...NONE, sent: 1 }],
        kept: kept([contact(1, "Ann")]),
      });
    });
    expect(line).toHaveTextContent(
      /^Synchronised at \d\d:\d\d\. To the phone: 1 contact\. The phone shows a result: press OK there/,
    );
    // the phone's own program is at it: one at a time
    act(() => {
      core.emitSync({ stage: "running", counts: [], kept: null });
    });
    expect(line).toHaveTextContent("The phone is synchronising…");
    expect(within(dialog).getByRole("button", { name: "Synchronise over the USB cable" })).toBeDisabled();
  });

  it("says why one with the computer broke off, until the next begins", async () => {
    const { core, dialog } = await opened();
    const line = within(dialog).getByRole("status");
    const why = "The cable was taken out before the end. Plug it in, then try again.";
    const left = kept([contact(1, "Ann")]);
    act(() => {
      core.emitPcSync({ stage: "running" });
    });
    act(() => {
      core.emitPcSync({ stage: "failed", why });
      core.emitSync({ stage: "ended", counts: [], kept: left });
    });
    expect(line).toHaveTextContent(why);
    expect(within(dialog).getByRole("region", { name: "Contacts (1)" })).toBeInTheDocument();
    act(() => {
      core.emitPcSync({ stage: "running" });
    });
    expect(line.textContent).toBe("Synchronising over the USB cable…");
    act(() => {
      core.emitPcSync({ stage: "done" });
      core.emitSync({ stage: "done", counts: [], kept: left });
    });
    expect(line).toHaveTextContent(/^Synchronised at \d\d:\d\d\. Nothing had changed\./);
    act(() => {
      core.emitSync({ stage: "running", counts: [], kept: null });
    });
    act(() => {
      core.emitSync({ stage: "ended", counts: [], kept: left });
    });
    expect(line.textContent).toBe(
      "The phone stopped before the end. If nobody cancelled it there, its screen says why.",
    );
  });

  it("restarts a phone that needs it first only once the person agrees", async () => {
    const { h, core, dialog } = await opened();
    const user = userEvent.setup();
    const [begin, stop] = [vi.fn(), vi.fn()];
    [h.core.synchronise, h.core.stopSynchronise] = [begin, stop];
    const line = within(dialog).getByRole("status");
    const why =
      "The phone has to restart once before it can synchronise. Save what you're writing first: an unsaved text and a running game are lost.";
    act(() => {
      core.emitPcSync({ stage: "needs_restart", why });
    });
    expect(line).toHaveTextContent(why);
    expect(begin).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Restart and synchronise" }));
    expect(begin.mock.calls).toEqual([[{ restart: true, air: false }]]);
    act(() => {
      core.emitPcSync({ stage: "restarting" });
    });
    expect(line).toHaveTextContent("The phone is restarting…");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(stop).toHaveBeenCalledOnce();
  });

  it("makes a phone ready before its Sync settings go, where it needs that", async () => {
    const { h, core, dialog } = await opened();
    const user = userEvent.setup();
    const begin = vi.fn();
    h.core.synchronise = begin;
    const cmd = vi.spyOn(h.core, "command");
    act(() => {
      h.store.setState(({ phone }) =>
        phone === null
          ? {}
          : {
              phone: {
                ...phone,
                face: { ...phone.face, abilities: { ...phone.face.abilities, sync: "sent_alone" as const } },
              },
            },
      );
    });
    await user.click(within(dialog).getByRole("button", { name: "send them first" }));
    expect(begin.mock.calls).toEqual([[{ air: true }]]);
    act(() => {
      core.emitPcSync({ stage: "running", air: true });
    });
    const line = within(dialog).getByRole("status");
    expect(line).toHaveTextContent("Checking the phone…");
    act(() => {
      core.emitPcSync({ stage: "needs_restart", why: "The phone has to restart once.", air: true });
    });
    expect(cmd).not.toHaveBeenCalled();
    expect(within(dialog).queryByText(/^First set the phone's clock/)).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: "Restart the phone" }));
    expect(begin).toHaveBeenLastCalledWith({ restart: true, air: true });
    act(() => {
      core.emitPcSync({ stage: "ready", air: true });
    });
    expect(cmd).toHaveBeenCalledWith({ cmd: "settings", what: "sync" });
    expect(within(dialog).getByRole("button", { name: "Synchronise over the USB cable" })).toBeEnabled();
  });

  it("offers a phone's further links under the first, and says which it goes over", async () => {
    const { h, core, dialog } = await opened();
    const user = userEvent.setup();
    const [begin, stop] = [vi.fn(), vi.fn()];
    [h.core.synchronise, h.core.stopSynchronise] = [begin, stop];
    const buttons = () => within(dialog).queryAllByRole("button", { name: /^Synchronise|^Restart/ });
    const named = () => buttons().map((b) => b.textContent.trim());
    expect(named()).toEqual(["Synchronise over the USB cable"]);
    act(() => {
      h.store.setState(({ phone }) => {
        if (phone === null) return {};
        const before = ["Turn on Bluetooth: Menu › Bluetooth: On"];
        return { phone: { ...phone, face: { ...phone.face, sync_also: [{ via: "bluetooth" as const, before }] } } };
      });
    });
    expect(named()).toEqual(["Synchronise over the USB cable", "Synchronise over Bluetooth"]);
    expect(
      within(dialog).getByText(
        "First turn on Bluetooth: Menu › Bluetooth: On. Set its clock too, and leave it at its start screen.",
      ),
    ).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Synchronise over Bluetooth" }));
    expect(begin.mock.calls).toEqual([[{ over: "bluetooth" }]]);
    const line = within(dialog).getByRole("status");
    act(() => {
      core.emitPcSync({ stage: "running", over: "bluetooth" });
    });
    expect(line).toHaveTextContent("Synchronising over Bluetooth…");
    expect(named()).toEqual([]);
    // what the phone asks
    const why = "If the phone asks for a code, enter 1234. It waits only a short time.";
    act(() => {
      core.emitPcSync({ stage: "waiting", why, over: "bluetooth" });
    });
    expect(line).toHaveTextContent(why);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(stop).toHaveBeenCalledOnce();
    act(() => {
      core.emitPcSync({ stage: "failed", why: "The phone was not found.", over: "bluetooth" });
    });
    expect(named()).toHaveLength(2);
    // a restart it needs first is for the link that was asked for
    act(() => {
      core.emitPcSync({ stage: "needs_restart", why: "The phone has to restart once.", over: "bluetooth" });
    });
    expect(named()).toEqual(["Restart and synchronise"]);
    await user.click(within(dialog).getByRole("button", { name: "Restart and synchronise" }));
    expect(begin.mock.calls[1]).toEqual([{ restart: true, air: false, over: "bluetooth" }]);
  });

  it("says why a version's synchronisation is left out, and only gives back what is kept", async () => {
    const { h, core, dialog } = await opened();
    const buttons = () =>
      within(dialog)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label") ?? b.textContent);
    const why = "This phone's software stops for good, so this is left out.";
    act(() => {
      h.store.setState(({ phone }) => {
        if (phone === null) return {};
        const face = { ...phone.face, abilities: { ...phone.face.abilities, sync: "no" as const }, sync_off: why };
        delete face.sync_way;
        return { phone: { ...phone, face } };
      });
    });
    expect(within(dialog).getByText(why)).toBeInTheDocument();
    expect(within(dialog).queryByText(SYNC_EMPTY)).toBeNull();
    expect(buttons()).toEqual(["Close", "Close"]); // the cross, and a phone's
    expect(dialog.querySelector('[data-slot="dialog-body"]')).toBeNull(); // no empty strip under it
    expect(dialog.classList.contains("phone:h-full")).toBe(false); // nor an empty sheet
    // what an earlier version kept, a synchronisation of then cut off
    act(() => {
      core.emitSync({
        stage: "ended",
        counts: [],
        kept: { ...kept([contact(1, "Ann")]), unsure: ["Ann"], refused: ["Bob"], short: true },
      });
    });
    expect(within(dialog).getByRole("region", { name: "Contacts (1)" })).toBeInTheDocument();
    expect(dialog.classList.contains("phone:h-full")).toBe(true);
    expect(buttons().filter((b) => b !== "Close" && !b.includes("Ann"))).toEqual(["Save all"]);
    expect(
      dialog.querySelector("[data-sync-line], [data-sync-unsure], [data-sync-refused], [data-sync-short]"),
    ).toBeNull();
  });

  it("names what may be at the phone, and sends it there when asked to", async () => {
    const { h, core, dialog } = await opened();
    const user = userEvent.setup();
    const some = kept([contact(1, "Ann"), contact(2, "Bob"), contact(3, "Cid")]);
    act(() => {
      core.emitSync({ stage: "ended", counts: [], kept: { ...some, unsure: ["Bob", ""] } });
    });
    const part = within(dialog).getByRole("region", { name: "Not certain whether these are on the phone (2)" });
    const names = within(part).getAllByRole("listitem");
    expect(names.map((n) => n.textContent)).toEqual(["Bob", "No name"]);
    const cmd = vi.spyOn(h.core, "command");
    await user.click(within(dialog).getByRole("button", { name: "Send anyway (may double them)" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "sync_in", files: [], again: true });
    act(() => {
      core.emitSync({ stage: "ended", counts: [], kept: some });
    });
    expect(within(dialog).queryByRole("region", { name: /Not certain/ })).toBeNull();
  });

  it("names what the phone did not take", async () => {
    const { core, dialog } = await opened();
    const counts = [
      { store: "contacts" as const, added: 0, changed: 0, deleted: 0, sent: 0, refused: 1, deletions: 0 },
    ];
    act(() => {
      core.emitSync({ stage: "done", counts, kept: { ...kept([contact(1, "Ann")]), refused: ["Ann"] } });
    });
    expect(within(dialog).getByRole("status").textContent).toContain("The phone did not take 1 contact.");
    const part = within(dialog).getByRole("region", { name: "Not taken by the phone (1)" });
    const names = within(part).getAllByRole("listitem");
    expect(names.map((n) => n.textContent)).toEqual(["Ann"]);
    const mark = () => within(dialog).getByRole("status").querySelector("svg")?.classList.contains("text-warning");
    expect(mark()).toBe(true); // over, but not all of it is at the phone
    expect(within(dialog).queryByText(/^The phone went off/)).toBeNull();
    act(() => {
      core.emitSync({ stage: "done", counts, kept: { ...kept([contact(1, "Ann")]), short: true } });
    });
    expect(within(dialog).getByText(/^The phone went off in the middle/)).toBeTruthy();
    expect(mark()).toBe(false);
  });

  it("says that a deletion was answered with an error, not that the entry was not taken", async () => {
    const { core, dialog } = await opened();
    const counts = [{ store: "notes" as const, added: 0, changed: 0, deleted: 0, sent: 0, refused: 0, deletions: 1 }];
    act(() => {
      core.emitSync({ stage: "done", counts, kept: { ...kept([contact(1, "Ann")]), deletions: ["Milk and bread"] } });
    });
    const status = within(dialog).getByRole("status");
    expect(status.textContent).toContain("The phone answered with an error to 1 deletion.");
    expect(status.querySelector("svg")?.classList.contains("text-warning")).toBe(true);
    const part = within(dialog).getByRole("region", { name: "Not certain whether this is gone from the phone (1)" });
    expect(
      within(part)
        .getAllByRole("listitem")
        .map((n) => n.textContent),
    ).toEqual(["Milk and bread"]);
    expect(within(dialog).getByText(/if it is still there, delete it there\.$/)).toBeTruthy();
    expect(within(dialog).queryByText(/not taken/i)).toBeNull();
  });

  it("adds the files chosen and saves all it keeps", async () => {
    const { h, dialog } = await opened();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const input = dialog.querySelector<HTMLInputElement>('input[name="sync"]');
    if (input === null) throw new Error("no file input");
    fireEvent.change(input, { target: { files: [new File(["BEGIN"], "ann.vcf", { type: "text/vcard" })] } });
    await waitFor(() => {
      expect(cmd).toHaveBeenCalledWith({
        cmd: "sync_in",
        files: [{ name: "ann.vcf", data_url: "data:text/vcard;base64,QkVHSU4=" }],
      });
    });
    // the demo's service keeps its own phone's contacts then
    const save = within(dialog).getByRole("button", { name: "Save all" });
    await waitFor(() => {
      expect(save).toBeEnabled();
    });
    const saved = h.store.getState().sync.kept.files.map((f) => f.name);
    await user.click(save);
    expect(saved).toEqual(["contacts.vcf", "calendar.ics"]);
  });
});
