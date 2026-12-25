// SPDX-License-Identifier: MPL-2.0
// *Incoming text message…* on the demo core: a text, and a service message for a phone with a browser, each sent as the
// phone's command; what the network would not take is said under its field, and Send waits.

import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";

const phone = () => runningPhone("dies/ab12-0100/r3/final.nor");
type Phone = Awaited<ReturnType<typeof phone>>;

async function dialogOf(h: Phone): Promise<HTMLElement> {
  act(() => {
    h.store.getState().openDialog("sms");
  });
  return screen.findByRole("dialog", { name: "Incoming text message" });
}

const field = (dialog: HTMLElement, name: string) => within(dialog).getByRole("textbox", { name });
const type = (dialog: HTMLElement, name: string, value: string) =>
  fireEvent.change(field(dialog, name), { target: { value } });

describe("Incoming text message", () => {
  it("sends a text from a number or a name", async () => {
    const h = await phone();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    expect(within(dialog).getByRole("radio", { name: "Text" })).toBeChecked();
    type(dialog, "From", "MyBank");
    type(dialog, "Text", "Hello");
    await userEvent.setup().click(within(dialog).getByRole("button", { name: "Send" }));
    expect(cmd).toHaveBeenCalledWith({ cmd: "sms", from: "MyBank", text: "Hello" });
  });

  it("sends a service message that the phone shows, with its page and text", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.click(within(dialog).getByRole("radio", { name: "Service message" }));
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
    await user.click(within(dialog).getByRole("radio", { name: "Service message" }));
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
    await user.click(within(dialog).getByRole("radio", { name: "Service message" }));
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

  it("gives a phone without a browser texts alone, and no choice", async () => {
    const h = await phone();
    act(() => {
      const p = h.store.getState().phone;
      if (!p) return;
      const abilities = { ...p.face.abilities, browser: false };
      h.store.setState({ phone: { ...p, face: { ...p.face, abilities } } });
    });
    const dialog = await dialogOf(h);
    expect(within(dialog).queryByRole("radio")).toBeNull();
    expect(field(dialog, "From")).toBeVisible();
  });
});
