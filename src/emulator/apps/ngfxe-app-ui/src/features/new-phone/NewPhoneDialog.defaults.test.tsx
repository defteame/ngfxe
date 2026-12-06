// SPDX-License-Identifier: MPL-2.0
// A new phone's dialog takes its settings' words from a new phone's defaults as the core generates them
// (`@ngfxe/core`'s `DEFAULT_OPTIONS`, the Rust's `PhoneOptions::default`), with no words of its own to edit when a
// default changes; here, as a new default would have it, the camera and the microphone asked for when used, and the
// sound off.

import { DEFAULT_OPTIONS } from "@ngfxe/core";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import { renderIn, started } from "../../test/harness";

vi.mock("@ngfxe/core", async (original) => {
  const core = await original<typeof import("@ngfxe/core")>();
  // the camera's and the microphone's default changed (`ask`: asked for when the phone uses them), the sound off
  return { ...core, DEFAULT_OPTIONS: { ...core.DEFAULT_OPTIONS, camera: "ask", mic_file: "ask", sound: false } };
});

describe("a new phone's dialog", () => {
  it("says the generated defaults in its closed sections' lines, whatever they are", async () => {
    expect(DEFAULT_OPTIONS).toMatchObject({ camera: "ask", mic_file: "ask", sound: false });
    const h = await started({ tickMs: 20 });
    renderIn(h, <App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Demo Phone (AB-12)" }));
    const row = (await screen.findAllByRole("listitem", { name: /^V 01\.00 \(01-01-26\)/ }))[0];
    if (!row) throw new Error("no row");
    await user.click(within(row).getByRole("button", { name: /^Start a new phone instance from/ }));
    const dialog = await screen.findByRole("dialog", { name: "New phone instance" });
    const media = dialog.querySelector('[data-config-section="media"]');
    expect(media?.querySelector("[data-summary]")).toHaveTextContent(
      "Sound off · microphone: ask when used · camera: ask when used",
    );
    expect(dialog.querySelectorAll("[data-config-section][data-changed]")).toHaveLength(0);
  });
});
