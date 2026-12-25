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

/** The running phone without its operator network. */
function networkOff(h: Phone): void {
  act(() => {
    const p = h.store.getState().phone;
    if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: false } } });
  });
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
    expect(within(dialog).getByRole("radio", { name: "Text" })).toHaveFocus();
  });

  it("asks for the topic first where the phone shows only what comes after it", async () => {
    const h = await phone();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, face: { ...p.face, broadcast_topic_first: true } } });
    });
    const dialog = await dialogOf(h);
    await userEvent.setup().click(within(dialog).getByRole("radio", { name: "Cell broadcast" }));
    expect(within(dialog).getByText(/Turn the topic on in the phone first: Messages › Info messages\.$/)).toBeVisible();
  });

  it("sends a broadcast on a topic, and says where the phone chooses its topics", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    const dialog = await dialogOf(h);
    await user.click(within(dialog).getByRole("radio", { name: "Cell broadcast" }));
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

  it("says when a broadcast is too long", async () => {
    const h = await phone();
    const dialog = await dialogOf(h);
    await userEvent.setup().click(within(dialog).getByRole("radio", { name: "Cell broadcast" }));
    type(dialog, "Text", "x".repeat(1396));
    expect(within(dialog).getByText("Too long for a cell broadcast")).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Send" })).toBeDisabled();
  });

  /** The phone with a face that names neither or one of the two menus. */
  const without = (h: Phone, ...names: ("browser" | "broadcast_menu")[]) => {
    act(() => {
      const p = h.store.getState().phone;
      if (!p) return;
      const face = { ...p.face, abilities: { ...p.face.abilities, browser: !names.includes("browser") } };
      for (const n of names) if (n !== "browser") Reflect.deleteProperty(face, n);
      h.store.setState({ phone: { ...p, face } });
    });
  };

  it("offers a phone what its menus have", async () => {
    const h = await phone();
    without(h, "broadcast_menu");
    const dialog = await dialogOf(h);
    expect(
      within(dialog)
        .getAllByRole("radio")
        .map((r) => r.textContent),
    ).toEqual(["Text", "Service message"]);
  });

  it("gives a phone with no place for either texts alone, and no choice", async () => {
    const h = await phone();
    without(h, "browser", "broadcast_menu");
    networkOff(h);
    const dialog = await dialogOf(h);
    expect(within(dialog).queryByRole("radio")).toBeNull();
    expect(field(dialog, "From")).toBeVisible();
    expect(field(dialog, "From")).toHaveFocus();
  });
});
