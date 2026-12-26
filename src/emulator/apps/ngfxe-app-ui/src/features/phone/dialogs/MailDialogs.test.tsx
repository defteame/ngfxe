// SPDX-License-Identifier: MPL-2.0
// E-mail at the operator's mail service on the demo core: *Incoming e-mail…* puts one into the phone's mailbox, and
// says what the phone needs to fetch it, by the phone's own program; *Sent e-mail* shows, saves and sends back what the
// phone sent, its text shown and only its attached files named.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { DemoCore } from "../../../core/mock";
import type { Face, MailSent } from "../../../core/types";
import type { Harness } from "../../../test/harness";
import { runningPhone } from "../../../test/app";
import { MAIL_FILES_MAX, MAILBOX_TEXT } from "../../../model/messages/mail";

const phone = () => runningPhone("dies/ab12-0100/r3/final.nor");

const PICTURE = { name: "Image(001).jpg", data_url: "data:image/jpeg;base64,/9j/2w==" };

/** An e-mail the phone sent, as the core reports it. */
const SENT: MailSent = {
  id: 2,
  to: ["friend@example.com"],
  subject: "Re: Lunch",
  text: "At one.",
  folder: "phones/demo/mail/20261225-120000-sent-2",
  files: [PICTURE],
};

/** The running phone with another e-mail program. */
function withMail(h: Harness, mail: Face["abilities"]["mail"]) {
  act(() => {
    const p = h.store.getState().phone;
    if (p === null) throw new Error("no phone");
    h.store.setState({ phone: { ...p, face: { ...p.face, abilities: { ...p.face.abilities, mail } } } });
  });
}

async function opened(h: Harness) {
  act(() => {
    h.store.getState().openDialog("mail");
  });
  return screen.findByRole("dialog", { name: "Incoming e-mail" });
}

describe("Incoming e-mail", () => {
  it("puts one into the phone's mailbox, from the Phone menu, with a file", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Incoming e-mail…" }));
    const dialog = await screen.findByRole("dialog", { name: "Incoming e-mail" });
    const send = within(dialog).getByRole("button", { name: "Send" });
    expect(send).toBeDisabled();
    expect(within(dialog).getByText("Add a subject, a text or a file")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("From")).toHaveValue("friend@example.com");
    await user.type(within(dialog).getByLabelText(/^Subject/), "Lunch");
    await user.type(within(dialog).getByLabelText("Text"), "At one?");
    const input = dialog.querySelector<HTMLInputElement>('input[name="file"]');
    if (input === null) throw new Error("no file input");
    fireEvent.change(input, { target: { files: [new File(["abc"], "a.txt", { type: "text/plain" })] } });
    expect(await within(dialog).findByText(/a\.txt/)).toBeInTheDocument();
    await waitFor(() => {
      expect(send).toBeEnabled();
    });
    await user.click(send);
    expect(cmd).toHaveBeenCalledWith({
      cmd: "mail_in",
      from: "friend@example.com",
      subject: "Lunch",
      text: "At one?",
      files: [{ name: "a.txt", data_url: "data:text/plain;base64,YWJj" }],
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
  });

  it("says a file's limit only when one is too large", async () => {
    const h = await phone();
    const dialog = await opened(h);
    expect(within(dialog).queryByText(/KB/)).toBeNull();
    const input = dialog.querySelector<HTMLInputElement>('input[name="file"]');
    if (input === null) throw new Error("no file input");
    fireEvent.change(input, { target: { files: [new File([new Uint8Array(MAIL_FILES_MAX + 1)], "big.bin")] } });
    expect(await within(dialog).findByText("The file is larger than 369 KB")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
  });

  it("has the settings sent from its own line where the phone takes them, and stays open", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const dialog = await opened(h);
    // (a link's box parts it from the full stop, for whoever hears it)
    expect(dialog).toHaveAccessibleDescription(
      /^The phone's mailbox is inside ngfxe and reaches nobody else\. The e-mail waits there until the phone fetches it or is switched off\. If the phone has no e-mail settings yet, send them first ?\.$/,
    );
    const cmd = vi.spyOn(h.core, "command");
    await user.click(within(dialog).getByRole("button", { name: "send them first" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "settings", what: "mail" });
    expect(dialog).toBeInTheDocument();
    expect(within(dialog).queryByText("mail.operator")).toBeNull();
  });

  it("shows the settings to type into a phone that takes none, with a button that copies them", async () => {
    const h = await phone();
    withMail(h, "typed");
    const user = userEvent.setup();
    const dialog = await opened(h);
    expect(within(dialog).queryByRole("button", { name: "send them first" })).toBeNull();
    expect(within(dialog).getByText("phone@operator")).toBeInTheDocument();
    expect(within(dialog).getAllByText("mail.operator")).toHaveLength(2);
    const copied = vi.fn();
    act(() => {
      h.store.setState({ copyText: copied });
    });
    await user.click(within(dialog).getByRole("button", { name: "Copy" }));
    expect(copied).toHaveBeenCalledWith(MAILBOX_TEXT, "E-mail settings");
    // no command of the menu sends what the phone does not take
    expect(screen.queryByRole("button", { name: "Send e-mail settings" })).toBeNull();
  });

  it("asks for the operator network first where it is off", async () => {
    const h = await phone();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: false } } });
    });
    const dialog = await opened(h);
    expect(within(dialog).getByText(/Emulate operator network is off/)).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "send them first" })).toBeNull();
  });

  it("is in no menu of a phone without an e-mail program", async () => {
    const h = await phone();
    const network = screen.getByRole("region", { name: "Network" });
    expect(within(network).getByRole("button", { name: "Incoming e-mail…" })).toBeInTheDocument();
    withMail(h, "no");
    expect(within(network).queryByRole("button", { name: /e-mail/ })).toBeNull();
  });
});

describe("Sent e-mail", () => {
  it("shows an e-mail's text, and names only its attached files", async () => {
    const h = await phone();
    const core = h.core as DemoCore;
    act(() => {
      core.emitMailSent({ ...SENT, id: 1, subject: "Hello", files: [] });
      core.emitMailSent(SENT);
      h.store.getState().openDialog("mail-sent");
    });
    const dialog = await screen.findByRole("dialog", { name: "Sent e-mail" });
    const card = within(dialog).getByRole("listitem", { name: "E-mail 2" });
    expect(within(card).getByText("At one.")).toBeInTheDocument();
    expect(within(card).getByRole("img", { name: PICTURE.name })).toHaveAttribute("src", PICTURE.data_url);
    expect(
      within(within(card).getByRole("list", { name: "Attached files" }))
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual(["Image(001).jpgimage/jpeg4 B"]);
    // no attached file: no line of them, and no text.txt
    const plain = within(dialog).getByRole("listitem", { name: "E-mail 1" });
    expect(within(plain).queryByRole("list")).toBeNull();
    expect(within(dialog).queryByText("text.txt")).toBeNull();
  });

  it("saves its text and files in the page, and sends it back", async () => {
    const h = await phone();
    const user = userEvent.setup();
    act(() => {
      (h.core as DemoCore).emitMailSent(SENT);
      h.store.getState().openDialog("mail-sent");
    });
    const card = await screen.findByRole("listitem", { name: "E-mail 2" });
    await user.click(within(card).getByRole("button", { name: "Save" }));
    expect(h.deps.saved.map((d) => [d.name, d.blob.type, d.blob.size])).toEqual([
      ["mail-2.txt", "text/plain;charset=utf-8", 7],
      ["mail-2-Image(001).jpg", "image/jpeg", 4],
    ]);
    const cmd = vi.spyOn(h.core, "command");
    await user.click(within(card).getByRole("button", { name: "Send back" }));
    expect(cmd).toHaveBeenCalledWith({
      cmd: "mail_in",
      from: "friend@example.com",
      subject: "Re: Lunch",
      text: "At one.",
      files: [PICTURE],
    });
  });
});
