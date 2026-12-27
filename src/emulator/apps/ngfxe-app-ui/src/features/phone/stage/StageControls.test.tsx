// SPDX-License-Identifier: MPL-2.0
// The stage's controls on the demo core: the Configuration section's stage row (Minimal, Screen light, and Phone lights
// on a phone with lights that signal; under a light, its strength and saturation sliders, Reset), a move shown at once
// and kept when it settles, and nothing written at the defaults. (The developer options and the dither:
// `../../developer/Developer.test.tsx`.)

import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";

type User = ReturnType<typeof userEvent.setup>;

/** The demo's phone running, the page on it; `kept`: what the browser kept before (the whole app's stage Screen light
 *  unless it says otherwise: a phone without lights of its own starts on Minimal); `lights`: the demo board's lights of
 *  its own and their script. */
const phone = (kept: Record<string, string> = {}, lights?: "ring") =>
  runningPhone("phone:everyday", {
    mock: { tickMs: 20, ...(lights ? { lights } : {}) },
    // a theme that gives the demo's board (CD-34) Phone lights where they signal, as the built themes give the RH-37
    stage: { default: "minimal", lights: ["CD-34"] },
    kept: { "ngfxe.stage": "dynamic", ...kept },
  });

/** The menu's Configuration section opened: its body. */
async function configuration(user: User): Promise<HTMLElement> {
  const header = screen.getByRole("button", { name: "Configuration" });
  if (header.getAttribute("aria-expanded") !== "true") await user.click(header);
  return screen.findByRole("region", { name: "Configuration" });
}

/** The stage's own element. */
function stage(): HTMLElement {
  const el = document.querySelector<HTMLElement>("[data-stage-lights]");
  if (!el) throw new Error("no stage");
  return el;
}

/** A slider moved to `percent`, not yet let go. */
function move(slider: HTMLElement, percent: number): void {
  fireEvent.input(slider, { target: { value: String(percent) } });
}

/** …and let go: its value settled. */
function settle(slider: HTMLElement, percent: number): void {
  move(slider, percent);
  fireEvent.change(slider, { target: { value: String(percent) } });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the stage's row of the Configuration section", () => {
  it("offers Minimal and Screen light, and under Screen light the light's two sliders at 100 % with Reset", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const config = await configuration(user);
    const row = config.querySelector<HTMLElement>('[data-config-row="stage"]');
    if (!row) throw new Error("no stage row");
    // in Look and feel, with the look and the screen's size; no mark of its own
    expect(row.closest('[role="region"]')).toHaveAccessibleName("Look and feel");
    expect(within(row).queryByText("This browser")).toBeNull();
    // each setting its name alone, no line under it
    expect(within(row).getByRole("radiogroup", { name: "Stage" })).toHaveTextContent(/^MinimalScreen light$/);
    const choice = within(row).getByRole("radiogroup", { name: "Stage" });
    const radios = within(choice).getAllByRole("radio");
    expect(radios).toHaveLength(2);
    const [minimal, dynamic] = radios;
    expect(dynamic).toBeChecked();
    expect(minimal).not.toBeChecked();
    const light = within(row).getByRole("group", { name: "The stage's light" });
    const strength = within(light).getByRole("slider", { name: "Strength" });
    const saturation = within(light).getByRole("slider", { name: "Saturation" });
    for (const s of [strength, saturation]) {
      // the platform's own range: its arrows, Page Up and Down, Home and End
      expect(s).toHaveAttribute("type", "range");
      expect([s.getAttribute("min"), s.getAttribute("max"), s.getAttribute("step")]).toEqual(["0", "200", "5"]);
      expect(s).toHaveValue("100");
      expect(s).toHaveAttribute("aria-valuetext", "100 %");
    }
    expect(within(light).getAllByText("100 %")).toHaveLength(2);
    // the sliders' names alone: no tooltip, no line restating them
    for (const s of [strength, saturation]) expect(s).not.toHaveAttribute("title");
    expect(light).not.toHaveTextContent("as designed");
    expect(within(light).getByRole("button", { name: "Reset the light's strength and saturation" })).toBeDisabled();
    // the defaults write nothing on the stage: the sheet's own values stand
    expect(h.store.getState().stageLight).toEqual({ strength: 1, saturation: 1 });
    expect(stage().style.getPropertyValue("--stage-light-strength")).toBe("");
    expect(stage().style.getPropertyValue("--stage-light-saturation")).toBe("");
    expect(stage()).not.toHaveAttribute("data-light-off");
    expect(stage()).not.toHaveAttribute("data-light-recoloured");
    expect(h.deps.stored.has("ngfxe.stage.strength")).toBe(false);
  });

  it("shows a slider's move on the stage at once, and keeps its value when it settles", async () => {
    vi.stubGlobal("CSS", { supports: () => true });
    const h = await phone();
    const user = userEvent.setup();
    const config = await configuration(user);
    const strength = within(config).getByRole("slider", { name: "Strength" });
    const light = within(config).getByRole("group", { name: "The stage's light" });
    // moved, not let go: on the stage and beside the slider — the store and the browser's storage as they were
    move(strength, 150);
    expect(stage().style.getPropertyValue("--stage-light-strength")).toBe("1.5");
    expect(within(light).getByText("150 %")).toBeInTheDocument();
    expect(strength).toHaveAttribute("aria-valuetext", "150 %");
    expect(h.store.getState().stageLight.strength).toBe(1);
    expect(h.deps.stored.has("ngfxe.stage.strength")).toBe(false);
    // let go: kept
    settle(strength, 150);
    expect(h.store.getState().stageLight).toEqual({ strength: 1.5, saturation: 1 });
    expect(h.deps.stored.get("ngfxe.stage.strength")).toBe("150");
    expect(h.deps.stored.get("ngfxe.stage.saturation")).toBe("100");
    // the saturation: the stage recoloured only when it is not the picture's
    const saturation = within(config).getByRole("slider", { name: "Saturation" });
    expect(saturation).toBeEnabled();
    settle(saturation, 0);
    expect(stage().style.getPropertyValue("--stage-light-saturation")).toBe("0");
    expect(stage()).toHaveAttribute("data-light-recoloured");
    expect(h.store.getState().stageLight).toEqual({ strength: 1.5, saturation: 0 });
    // no strength: the stage is Minimal's
    settle(strength, 0);
    expect(stage()).toHaveAttribute("data-light-off");
    expect(stage().style.getPropertyValue("--stage-light-strength")).toBe("0");
    // Reset: today's again, nothing left on the stage
    await user.click(within(config).getByRole("button", { name: "Reset the light's strength and saturation" }));
    expect(h.store.getState().stageLight).toEqual({ strength: 1, saturation: 1 });
    expect(stage().getAttribute("style") ?? "").not.toContain("--stage-light");
    expect(stage()).not.toHaveAttribute("data-light-off");
    expect(stage()).not.toHaveAttribute("data-light-recoloured");
    expect(strength).toHaveValue("100");
    expect(saturation).toHaveValue("100");
    expect(h.deps.stored.get("ngfxe.stage.strength")).toBe("100");
  });

  it("says where the browser cannot recolour the light, and leaves the strength to set", async () => {
    vi.stubGlobal("CSS", { supports: () => false });
    await phone();
    const config = await configuration(userEvent.setup());
    const saturation = within(config).getByRole("slider", { name: "Saturation" });
    expect(saturation).toBeDisabled();
    expect(saturation).toHaveAttribute("title", "Not in this browser");
    expect(within(config).getByRole("slider", { name: "Strength" })).toBeEnabled();
    expect(config).toHaveTextContent("No colour change in this browser.");
  });

  it("has no sliders on Minimal, nor a line in their place; the stage's View menu's switch is the same setting", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const config = await configuration(user);
    const choice = within(config).getByRole("radiogroup", { name: "Stage" });
    await user.click(within(choice).getByRole("radio", { name: /Minimal/ }));
    expect(h.store.getState().stage).toBe("minimal");
    // kept for the phone's model
    expect(h.deps.stored.get("ngfxe.stage.model.CD-34")).toBe("minimal");
    expect(within(config).queryByRole("slider", { name: "Strength" })).toBeNull();
    expect(config.querySelector("[data-stage-light-controls]")).toBeNull();
    // the stage's View menu (the status bar's): its Stage group the quick switch, and the way to the sliders under
    // every stage (under Minimal the section says why there is no light to set)
    const stageView = () => {
      const b = document.querySelector<HTMLElement>("[data-status-bar-end] [data-stage-view]");
      if (b === null) throw new Error("no stage View menu");
      return b;
    };
    await user.click(stageView());
    expect(await screen.findByRole("menuitemradio", { name: "Minimal" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByRole("menuitem", { name: "Strength and saturation…" })).not.toHaveAttribute("data-disabled");
    await user.click(screen.getByRole("menuitemradio", { name: "Screen light" }));
    expect(h.store.getState().stage).toBe("dynamic");
    expect(await within(config).findByRole("slider", { name: "Strength" })).toBeInTheDocument();
    await user.click(stageView());
    await user.click(await screen.findByRole("menuitem", { name: "Strength and saturation…" }));
    expect(h.store.getState().menu).toMatchObject({ panelOpen: true, section: "config" });
  });

  it("gives the keyboard back to the phone as a menu under the stage that the mouse opened closes, whatever picked its row", async () => {
    await phone();
    const user = userEvent.setup();
    const keys = document.querySelector("[data-phone-keys]");
    for (const [at, row] of [
      ["[data-stage-view]", "Minimal"],
      ["[data-size-words]", /^Fit/],
    ] as const) {
      const button = document.querySelector<HTMLElement>(`[data-status-bar-end] ${at}`);
      if (button === null) throw new Error(`no ${at}`);
      const pick = async () => {
        (await screen.findByRole("menuitemradio", { name: row })).focus();
        await user.keyboard("{Enter}");
        await waitFor(() => {
          expect(screen.queryByRole("menu")).toBeNull();
        });
      };
      await user.click(button);
      await pick();
      await waitFor(() => {
        expect(keys).toHaveFocus();
      });
      // opened from the keyboard: back to its button
      button.focus();
      await user.keyboard("{Enter}");
      await pick();
      await waitFor(() => {
        expect(button).toHaveFocus();
      });
      // Escape closes the open menu alone; on its closed button it goes to the phone
      await user.keyboard("{Enter}");
      await screen.findByRole("menuitemradio", { name: row });
      await user.keyboard("{Escape}");
      await waitFor(() => {
        expect(screen.queryByRole("menu")).toBeNull();
      });
      expect(button).toHaveFocus();
      await user.keyboard("{Escape}");
      expect(keys).toHaveFocus();
    }
  });

  it("puts the kept light on a stage as it is made", async () => {
    const h = await phone({ "ngfxe.stage.strength": "60", "ngfxe.stage.saturation": "140" });
    expect(h.store.getState().stageLight).toEqual({ strength: 0.6, saturation: 1.4 });
    expect(stage().style.getPropertyValue("--stage-light-strength")).toBe("0.6");
    expect(stage().style.getPropertyValue("--stage-light-saturation")).toBe("1.4");
    expect(stage()).toHaveAttribute("data-light-recoloured");
    const config = await configuration(userEvent.setup());
    expect(within(config).getByRole("slider", { name: "Strength" })).toHaveValue("60");
    expect(within(config).getByRole("slider", { name: "Saturation" })).toHaveValue("140");
    expect(within(config).getByRole("button", { name: "Reset the light's strength and saturation" })).toBeEnabled();
  });

  it("offers Phone lights on a phone with lights that signal, its default there, with the light's sliders", async () => {
    const h = await phone({}, "ring");
    // the whole app's Screen light is no choice about a phone's own lights: their setting is its default, where the
    // theme names its model
    expect(h.store.getState().stage).toBe("lights");
    const config = await configuration(userEvent.setup());
    const choice = within(config).getByRole("radiogroup", { name: "Stage" });
    expect(within(choice).getAllByRole("radio")).toHaveLength(3);
    expect(within(choice).getByRole("radio", { name: /Phone lights/ })).toBeChecked();
    expect(within(config).getByRole("slider", { name: "Strength" })).toBeInTheDocument();
  });
});
