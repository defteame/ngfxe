// SPDX-License-Identifier: MPL-2.0
// This device's camera and microphone in the page, on the demo core and a fake browser.

import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "../../app/App";
import { createMockCore } from "../../core/mock";
import type { MediaDeps } from "../../store/state";
import { createAppStore } from "../../store/store";
import { fakeDeps, renderIn, type Harness } from "../../test/harness";

/** A browser that allows its cameras and refuses its microphones. */
const media: MediaDeps = {
  devices: (kind) =>
    kind === "camera"
      ? Promise.resolve([
          { id: "c1", label: "Cam One" },
          { id: "c2", label: "Cam Two" },
        ])
      : Promise.reject(new DOMException("Permission denied", "NotAllowedError")),
  open: () => Promise.resolve({ getTracks: () => [] } as unknown as MediaStream),
};

/** The options' words in a select's group. */
function words(group: HTMLElement): (string | null)[] {
  return within(group)
    .getAllByRole("option")
    .map((o) => o.textContent);
}

async function home(browser: MediaDeps = media): Promise<Harness> {
  const core = createMockCore({ tickMs: 20 });
  const deps = { ...fakeDeps(), media: browser };
  const store = createAppStore(core, deps);
  await store.getState().start();
  const h = { core, store, deps };
  renderIn(h, <App />);
  await screen.findByRole("list", { name: "Phone instances" });
  return h;
}

describe("this device's camera and microphone", () => {
  it("are offered in the sources' selects, the browser's answer under each, and the phone shows them LIVE", async () => {
    const h = await home();
    const user = userEvent.setup();
    // the options are the phone's configuration: its Configure sheet
    await user.click(screen.getByRole("button", { name: "Actions for Everyday phone" }));
    await user.click(await screen.findByRole("menuitem", { name: /Configure/ }));
    await screen.findByRole("dialog", { name: "Configure Everyday phone" });
    const camera = screen.getByLabelText<HTMLSelectElement>("Camera input");
    const group = within(camera).getByRole("group", { name: "This device's cameras" });
    expect(words(group)).toEqual(["Use this device's camera…"]);
    // a new phone's camera and microphone are this computer's, asked for when the phone uses them
    expect(camera.value).toBe("demand");

    await user.selectOptions(camera, "ask");
    await waitFor(() => {
      expect(camera.value).toBe("live:c1");
    });
    expect(words(group)).toEqual(["Live: Cam One", "Live: Cam Two"]);
    expect(screen.getByText("Allowed: 2 cameras")).toHaveAttribute("role", "status");
    await user.selectOptions(camera, "live:c2");
    expect(h.store.getState().live.camera.chosen).toBe("c2");

    const mic = screen.getByLabelText<HTMLSelectElement>("Microphone input");
    expect([...mic.options].map((o) => o.textContent)).toEqual([
      "Ask when the phone uses it",
      "Test sound",
      "Sound file",
      "Silence",
      "Use this device's microphone…",
    ]);
    await user.selectOptions(mic, "ask");
    const refused = await screen.findByText("Microphone blocked: allow it in site settings");
    expect(refused).toHaveAttribute("role", "status");
    // back to the source it had: asked for when the phone uses it, a new phone's default
    expect(mic.value).toBe("demand");
    await user.selectOptions(mic, "file");
    expect(h.deps.picked).toEqual(["mic"]);
    // a picture not picked yet: the picker first, the camera as it was until one is
    await user.selectOptions(camera, "file");
    expect(h.deps.picked).toEqual(["mic", "camera"]);
    expect(camera.value).toBe("live:c2");

    // what the phone takes in from them is never kept: nothing to choose
    expect(screen.queryByLabelText("Save live camera and microphone with recordings")).toBeNull();

    await user.click(screen.getByRole("button", { name: "Save" }));
    await user.click(screen.getByRole("button", { name: "Start Everyday phone" }));
    // the status bar's mark
    const pill = await screen.findByTitle(
      "Camera in use (Cam Two, the demo core shows no picture of it) — click to stop",
    );
    expect(pill).toHaveAttribute("role", "status");
    expect(pill).toHaveTextContent("LIVE camera");
    // the status says it too (the menu's Status section)
    await user.click(screen.getByRole("button", { name: "Status" }));
    expect(screen.getByText("LIVE: Cam Two")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "All phones" }));
    await user.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Stop now" }));
    await screen.findByRole("list", { name: "Phone instances" });
    expect(screen.queryByText("LIVE camera")).toBeNull();
  });

  it("the camera the browser opens with none chosen is the one shown, though it is listed second", async () => {
    await home({
      ...media,
      devices: () =>
        Promise.resolve([
          { id: "front", label: "Front Camera" },
          { id: "back", label: "Back Camera", given: true },
        ]),
    });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Actions for Everyday phone" }));
    await user.click(await screen.findByRole("menuitem", { name: /Configure/ }));
    await screen.findByRole("dialog", { name: "Configure Everyday phone" });
    const camera = screen.getByLabelText<HTMLSelectElement>("Camera input");
    await user.selectOptions(camera, "ask");
    await waitFor(() => {
      expect(camera.selectedOptions[0]).toHaveTextContent("Live: Back Camera");
    });
  });
});
