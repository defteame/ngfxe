// SPDX-License-Identifier: MPL-2.0
// A Java app offered over the air on the demo core: *Java app over the air…* and its dialog, which says where the app
// appears (the running phone's way to the operator's home page), takes the .jad and the .jar as `data:` URLs, refuses a
// file past the server's bound, and sends the phone's command once both are read; its answer a toast.

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { JAR_MAX, otaAppears } from "../../../model/messages/ota";
import { runningPhone } from "../../../test/app";

const phone = () => runningPhone("dies/ab12-0100/r3/final.nor");

function choose(dialog: HTMLElement, which: "jad" | "jar", f: File) {
  const input = dialog.querySelector<HTMLInputElement>(`input[name="${which}"]`);
  expect(input).not.toBeNull();
  if (input) fireEvent.change(input, { target: { files: [f] } });
}

describe("Java app over the air", () => {
  it("says where the app appears, and offers both files from the Phone menu", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const cmd = vi.spyOn(h.core, "command");
    await user.click(screen.getByRole("menuitem", { name: "Phone" }));
    await user.click(await screen.findByRole("menuitem", { name: "Java app over the air…" }));
    const dialog = await screen.findByRole("dialog", { name: "Java app over the air" });
    // under the title, where the app appears alone: no word of a cover
    expect(dialog).not.toHaveTextContent(/cover/i);
    const offer = within(dialog).getByRole("button", { name: "Offer" });
    expect(offer).toBeDisabled();
    expect(within(dialog).getByText("Choose a JAD and a JAR file")).toBeInTheDocument();
    choose(dialog, "jad", new File(["MIDlet-Name: A\n"], "a.jad", { type: "text/vnd.sun.j2me.app-descriptor" }));
    await within(dialog).findByText("a.jad");
    // the descriptor alone is not a suite
    expect(offer).toBeDisabled();
    choose(dialog, "jar", new File(["PK\u0003\u0004"], "a.jar", { type: "application/java-archive" }));
    await within(dialog).findByText("a.jar");
    await waitFor(() => {
      expect(offer).toBeEnabled();
    });
    expect(within(dialog).queryByText("Choose a JAD and a JAR file")).toBeNull();
    await user.click(offer);
    expect(cmd).toHaveBeenCalledWith({
      cmd: "ota_offer",
      jad: expect.stringMatching(/^data:text\/vnd\.sun\.j2me\.app-descriptor;base64,/) as string,
      jar: expect.stringMatching(/^data:application\/java-archive;base64,UEsDBA==$/) as string,
    });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // the core's answer is a toast as well as the hint line's (the network's commands')
    expect(h.store.getState().notice).toMatchObject({ answers: true, error: false });
  });

  it("says before Offer where the app appears: the running phone's way to the home page, else the browser's", async () => {
    const h = await phone();
    const home = (way: string | undefined) => {
      const p = h.store.getState().phone;
      if (!p) return;
      const { browser_home: _, ...face } = p.face;
      h.store.setState({ phone: { ...p, face: way === undefined ? face : { ...face, browser_home: way } } });
    };
    act(() => {
      home(undefined);
      h.store.getState().openDialog("ota");
    });
    let dialog = await screen.findByRole("dialog", { name: "Java app over the air" });
    // a build that names no way: the browser's home page
    expect(within(dialog).getByText(otaAppears(undefined), { exact: false })).toBeVisible();
    act(() => {
      h.store.getState().closeDialog();
      home("Services › Home");
      h.store.getState().openDialog("ota");
    });
    dialog = await screen.findByRole("dialog", { name: "Java app over the air" });
    const said = within(dialog).getByText(otaAppears("Services › Home"), { exact: false });
    expect(said).toBeVisible();
    expect(said.textContent).toContain("then open Services › Home.");
    expect(dialog.getAttribute("aria-describedby")).toBe(said.id);
  });

  it("refuses an archive past the operator's bound, in the dialog", async () => {
    const h = await phone();
    act(() => {
      h.store.getState().openDialog("ota");
    });
    const dialog = await screen.findByRole("dialog", { name: "Java app over the air" });
    choose(dialog, "jar", new File([new Uint8Array(JAR_MAX + 1)], "big.jar", { type: "application/java-archive" }));
    expect(await within(dialog).findByText("The .jar file is larger than 307 KB")).toBeVisible();
    expect(within(dialog).getByRole("button", { name: "Offer" })).toBeDisabled();
  });

  it("opens on its first file with the operator network off, the notice's way to Configuration before it", async () => {
    const h = await phone();
    act(() => {
      const p = h.store.getState().phone;
      if (p) h.store.setState({ phone: { ...p, options: { ...p.options, network: false } } });
      h.store.getState().openDialog("ota");
    });
    const dialog = await screen.findByRole("dialog", { name: "Java app over the air" });
    expect(within(dialog).getByText(/Emulate operator network is off/)).toBeInTheDocument();
    await waitFor(() => {
      expect(document.activeElement).toBe(within(dialog).getByLabelText("JAD file"));
    });
    // the notice's link is a Tab back
    await userEvent.setup().tab({ shift: true });
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Configuration" }));
  });

  it("is in the menu's Actions and the palette too", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const network = screen.getByRole("region", { name: "Network" });
    await user.click(within(network).getByRole("button", { name: "Java app over the air…" }));
    expect(h.store.getState().dialog).toBe("ota");
    act(() => {
      h.store.getState().closeDialog();
    });
    act(() => {
      h.store.getState().setPalette(true);
    });
    const palette = await screen.findByRole("dialog", { name: "Commands" });
    expect(within(palette).getByRole("option", { name: /Java app over the air…/ })).toBeInTheDocument();
  });
});
