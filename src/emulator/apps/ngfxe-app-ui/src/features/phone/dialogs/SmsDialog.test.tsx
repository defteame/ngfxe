// SPDX-License-Identifier: MPL-2.0
// *Incoming message…* on the demo core: a text, and what the phone's description says it takes besides, a service
// message, a cell broadcast, a position request, the special texts, each sent as the phone's command; what the network
// would not take is said under its field, and Send waits.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { PhoneStatus } from "../../../core/types";
import { runningPhone } from "../../../test/app";

const phone = () => runningPhone("dies/ab12-0100/r3/final.nor");
type Phone = Awaited<ReturnType<typeof phone>>;

async function dialogOf(h: Phone): Promise<HTMLElement> {
  act(() => {
    h.store.getState().openDialog("sms");
  });
  return screen.findByRole("dialog", { name: "Incoming message" });
}

/** The running phone without its operator network. */
function networkOff(h: Phone): void {
  act(() => {
    const p = h.store.getState().phone;
    if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: false } } });
  });
}

const field = (dialog: HTMLElement, name: string) => within(dialog).getByRole("textbox", { name });
const kinds = (dialog: HTMLElement) => within(dialog).getByRole("combobox", { name: "Kind" });
const type = (dialog: HTMLElement, name: string, value: string) =>
  fireEvent.change(field(dialog, name), { target: { value } });

/** Chooses `f` in the dialog's file field, once it is there. */
async function choose(dialog: HTMLElement, f: File): Promise<void> {
  const input = await waitFor(() => {
    const found = dialog.querySelector<HTMLInputElement>('input[type="file"]');
    expect(found).not.toBeNull();
    return found;
  });
  if (input) fireEvent.change(input, { target: { files: [f] } });
}

describe("Incoming message", () => {
  it("sends a text from a number or a name", async () => {
    const h = await phone();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    expect(kinds(dialog)).toHaveValue("text");
    type(dialog, "From", "MyBank");
    type(dialog, "Text", "Hello");
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "sms", from: "MyBank", text: "Hello" });
  });

  it("sends a flash message, which the phone shows as it comes", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Flash message");
    expect(within(dialog).getByText("The phone shows it as soon as it comes.")).toBeVisible();
    type(dialog, "Text", "x".repeat(161));
    expect(within(dialog).getByText("2 texts")).toBeVisible();
    type(dialog, "Text", "Look up");
    await user.click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "sms", from: "+15550100", text: "Look up", flash: true });
  });

  it("sends a service message that the phone shows, with its page and text", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Service message");
    expect(within(dialog).queryByRole("textbox", { name: "From" })).toBeNull();
    expect(within(dialog).getByText("A link from the operator. The phone offers to open the page.")).toBeVisible();
    type(dialog, "Page", "http://wap.operator/news");
    type(dialog, "Text", "News");
    await user.click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "service", opens: false, url: "http://wap.operator/news", text: "News" });
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
  });

  it("sends one whose page the phone opens by itself, without a text", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Service message");
    type(dialog, "Text", "not sent");
    await user.click(within(dialog).getByRole("radio", { name: "Open the page" }));
    expect(within(dialog).queryByRole("textbox", { name: "Text" })).toBeNull();
    expect(within(dialog).getByText(/The phone opens the page by itself/)).toBeVisible();
    await user.click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "service", opens: true, url: "http://10.64.0.1/", text: "" });
  });

  it("says why a service message can't be sent, and Send waits", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Service message");
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeEnabled();
    type(dialog, "Page", "wap.operator");
    expect(within(dialog).getByText("An address starts with http:// or https:// and has no spaces")).toBeVisible();
    expect(send).toBeDisabled();
    type(dialog, "Page", "http://wap.operator/");
    type(dialog, "Text", "x".repeat(500));
    expect(within(dialog).getByText("Too long for a service message")).toBeVisible();
    expect(send).toBeDisabled();
  });

  it("says that the network is off, with the way to Configuration", async () => {
    const h = await phone();
    const needed = /is off: turn it on in/;
    const dialog = await dialogOf(h);
    expect(within(dialog).queryByText(needed)).toBeNull();
    networkOff(h);
    expect(within(dialog).getByText(needed)).toBeVisible();
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Configuration" }));
    expect(h.store.getState().dialog).toBeNull();
  });

  it("starts at the choice of a kind, not at the notice's way to Configuration", async () => {
    const h = await phone();
    networkOff(h);
    const dialog = await dialogOf(h);
    expect(within(dialog).getByRole("button", { name: "Configuration" })).toBeVisible();
    expect(kinds(dialog)).toHaveFocus();
  });

  it("asks for the topic first where the phone shows only what comes after it", async () => {
    const h = await phone();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, face: { ...p.face, broadcast_topic_first: true } } });
    });
    const dialog = await dialogOf(h);
    await userEvent.setup().selectOptions(kinds(dialog), "Cell broadcast");
    expect(within(dialog).getByText(/Turn the topic on in the phone first: Messages › Info messages\.$/)).toBeVisible();
  });

  it("sends a broadcast on a topic, and says where the phone chooses its topics", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Cell broadcast");
    expect(within(dialog).queryByRole("textbox", { name: "From" })).toBeNull();
    expect(within(dialog).getByText(/turned on in its own menu: Messages › Info messages\.$/)).toBeVisible();
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    type(dialog, "Text", "Roads are closed today");
    for (const bad of ["1000", "", "-1", "4.5", "forty"]) {
      type(dialog, "Topic", bad);
      expect(within(dialog).getByText("A topic is a number from 0 to 999")).toBeVisible();
      expect(send).toBeDisabled();
    }
    type(dialog, "Topic", "040");
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({ cmd: "broadcast", topic: 40, text: "Roads are closed today" });
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
  });

  /** What ends each phone's `told`. */
  const tells = new WeakMap<Phone, () => void>();

  /**
   * The phone with what its status says of the network and of position requests. The demo core reports its own status
   * again and again, so what was told is put back after each report.
   */
  const told = (h: Phone, status: Partial<Pick<PhoneStatus, "net" | "takes_positions">>) => {
    const tell = () => {
      const p = h.store.getState().phone;
      if (!p) return;
      const now = { ...p.status, ...status };
      if (now.net === p.status.net && now.takes_positions === p.status.takes_positions) return;
      h.store.setState({ phone: { ...p, status: now } });
    };
    tells.get(h)?.();
    act(tell);
    tells.set(h, h.store.subscribe(tell));
  };

  it("asks the phone where it is", async () => {
    const h = await phone();
    told(h, { net: "registered", takes_positions: true });
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Position request");
    expect(within(dialog).getByText(/You accept or refuse on the phone/)).toBeVisible();
    expect(within(dialog).queryByRole("textbox", { name: "Text" })).toBeNull();
    type(dialog, "From", "");
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
    type(dialog, "From", "Ann");
    await user.click(within(dialog).getByRole("radio", { name: "Allowed" }));
    await user.click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "position", from: "Ann", allows: true });
  });

  it("asks only a phone that is on the network and told that it takes position requests", async () => {
    const h = await phone();
    told(h, { net: "searching", takes_positions: null });
    const dialog = await dialogOf(h);
    await userEvent.setup().selectOptions(kinds(dialog), "Position request");
    expect(within(dialog).getByText("The phone is not on the network yet")).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
    told(h, { net: "registered", takes_positions: null });
    expect(within(dialog).getByText(/send it a text message first/)).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
    // a wait is no mistake of the person's, in no field
    expect(kinds(dialog)).toHaveAccessibleDescription(/send it a text message first/);
    expect(kinds(dialog)).not.toBeInvalid();
    expect(field(dialog, "From")).not.toBeInvalid();
    // the open window follows what the phone tells
    told(h, { net: "registered", takes_positions: true });
    expect(within(dialog).queryByText(/send it a text message first/)).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeEnabled();
  });

  it("says in the open window that the phone takes no position requests, and offers none after it", async () => {
    const h = await phone();
    told(h, { net: "registered", takes_positions: null });
    const user = userEvent.setup();
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Position request");
    told(h, { net: "registered", takes_positions: false });
    expect(kinds(dialog)).toHaveValue("position");
    expect(within(dialog).getByText("This phone's software takes no position requests")).toBeVisible();
    expect(kinds(dialog)).toBeInvalid();
    expect(field(dialog, "From")).not.toBeInvalid();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    const again = await dialogOf(h);
    expect(kinds(again)).toHaveValue("text");
    expect(within(kinds(again)).queryByRole("option", { name: "Position request" })).toBeNull();
  });

  it("says when a broadcast is too long", async () => {
    const h = await phone();
    const dialog = await dialogOf(h);
    await userEvent.setup().selectOptions(kinds(dialog), "Cell broadcast");
    type(dialog, "Text", "x".repeat(1396));
    expect(within(dialog).getByText("Too long for a cell broadcast")).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
  });

  it("sends a business card, a calendar entry and a tone from a file", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Business card");
    expect(within(dialog).queryByRole("textbox", { name: "Text" })).toBeNull();
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    const card = "BEGIN:VCARD\r\nN:Lind;Ann\r\nEND:VCARD\r\n";
    await choose(dialog, new File([card], "ann.vcf", { type: "text/vcard" }));
    await waitFor(() => {
      expect(send).toBeEnabled();
    });
    type(dialog, "From", "Ann");
    // one kind's file is nothing to another
    await user.selectOptions(kinds(dialog), "Ringtone");
    expect(send).toBeDisabled();
    await user.selectOptions(kinds(dialog), "Business card");
    expect(send).toBeDisabled();
    await choose(dialog, new File([card], "ann.vcf", { type: "text/vcard" }));
    await waitFor(() => {
      expect(send).toBeEnabled();
    });
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({ cmd: "smart", from: "Ann", kind: "card", content: card });
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
  });

  it("sends a bookmark once it has a name", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.selectOptions(kinds(dialog), "Bookmark");
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    expect(await within(dialog).findByRole("textbox", { name: "Name" })).toBeVisible();
    type(dialog, "Page", "http://wap.operator/news");
    type(dialog, "Name", " News ");
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({
      cmd: "smart",
      from: "+15550100",
      kind: "bookmark",
      content: "http://wap.operator/news News",
    });
  });

  it("says what can't go under a picture", async () => {
    const h = await phone();
    const dialog = await dialogOf(h);
    await userEvent.setup().selectOptions(kinds(dialog), "Picture message");
    expect(await within(dialog).findByText("Sent in black and white, 72 × 28 dots.")).toBeVisible();
    type(dialog, "Text", "Привіт");
    expect(within(dialog).getByText("Only Latin letters can go under a picture")).toBeVisible();
    type(dialog, "Text", "x".repeat(121));
    expect(within(dialog).getByText("Too long: 120 characters at most")).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
  });

  /** The phone with a face that lacks some of what the dialog goes by. */
  const without = (h: Phone, ...names: ("browser" | "broadcast_menu" | "special_texts" | "flash_texts")[]) => {
    act(() => {
      const p = h.store.getState().phone;
      if (!p) return;
      const face = { ...p.face, abilities: { ...p.face.abilities, browser: !names.includes("browser") } };
      for (const n of names) if (n !== "browser") Reflect.deleteProperty(face, n);
      h.store.setState({ phone: { ...p, face } });
    });
  };

  it("offers a phone what it takes", async () => {
    const h = await phone();
    without(h, "broadcast_menu", "special_texts", "flash_texts");
    told(h, { takes_positions: false });
    const dialog = await dialogOf(h);
    expect(
      within(kinds(dialog))
        .getAllByRole("option")
        .map((r) => r.textContent),
    ).toEqual(["Text message", "Service message"]);
  });

  it("gives a phone that takes none of them texts alone, and no choice", async () => {
    const h = await phone();
    without(h, "browser", "broadcast_menu", "special_texts", "flash_texts");
    told(h, { takes_positions: false });
    networkOff(h);
    const dialog = await dialogOf(h);
    expect(within(dialog).queryByRole("combobox")).toBeNull();
    expect(field(dialog, "From")).toBeVisible();
    expect(field(dialog, "From")).toHaveFocus();
  });
});
