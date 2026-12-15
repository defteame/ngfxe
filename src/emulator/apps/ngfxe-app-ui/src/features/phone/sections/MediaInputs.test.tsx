// SPDX-License-Identifier: MPL-2.0
// Status's camera and microphone (`./MediaInputs.tsx`) on the demo core: inputs changed while the phone runs (at once,
// or waiting for a restart), the camera's preview, the microphone's level, and on the desktop its own answers and first
// question (`../dialogs/MediaAccessDialog.tsx`).

import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { createMockCore, type DemoCore } from "../../../core/mock";
import type { Core, CoreInfo } from "../../../core/types";
import { MEDIA_GROUP } from "../../../store/store";
import { type Harness } from "../../../test/harness";
import { levelFill, micValue, previewPixels } from "./MediaInputs";
import { runningPhone } from "../../../test/app";

/** A running demo phone, Status open at its camera and microphone; `host`: the desktop app's core. */
async function phone(host = false): Promise<Harness & { demo: DemoCore }> {
  const demo = createMockCore({ tickMs: 20 });
  const core: Core = host
    ? {
        ...demo,
        ready: async (): Promise<CoreInfo> => {
          const info = await demo.ready();
          return { ...info, capabilities: [...info.capabilities, "host_capture"] };
        },
        devices: () => Promise.resolve({ cameras: ["USB Cam"], mics: ["USB Mic"], error: null }),
        hostCamera: () => undefined,
        hostMic: () => undefined,
      }
    : demo;
  const h = await runningPhone("dies/ab12-0100/r3/final.nor", { core });
  act(() => {
    h.store.getState().setMenu(true, "status", MEDIA_GROUP);
  });
  return { ...h, demo };
}

const group = () => {
  const g = document.querySelector<HTMLElement>('[data-menu-group="media"]');
  if (g === null) throw new Error("no camera and microphone group");
  return g;
};

describe("Status's camera and microphone", () => {
  it("change the camera while the phone runs: the test card, a picture, your device's — at once, kept, the configuration the same", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const camera = within(group()).getByRole<HTMLSelectElement>("combobox", { name: /^Camera input/ });
    // a new phone's: your device's camera, asked for when the phone uses it
    expect(camera.value).toBe("ask");
    // the configuration's words, in its order
    expect([...camera.options].map((o) => o.textContent)).toEqual([
      "Ask when the phone uses it",
      "Test card",
      "Picture file",
      "None",
    ]);
    // (the microphone the test sound: the camera alone asked for on demand, its use watched since Power on)
    await user.selectOptions(within(group()).getByRole("combobox", { name: /^Microphone input/ }), "builtin");
    await user.selectOptions(camera, "pattern");
    // nothing asked for on demand any more: the phone's use no longer watched
    expect(h.demo.watching()).toBe(false);
    // at once: the core's camera sees its test card, the phone keeps it, nothing waits for a restart
    expect(h.demo.sources().at(-1)).toEqual({ scene: "pattern", path: "" });
    expect(h.store.getState().phone?.options.camera).toBe("pattern");
    expect(h.store.getState().pending.options).toEqual({});
    // a picture not picked yet: the picker first; its file then the camera's (as the picker's import gives it)
    await user.selectOptions(camera, "file");
    expect(h.deps.picked.at(-1)).toBe("camera");
    act(() => {
      h.store.getState().changeRunning({ camera: "file", camera_file: "media/card.png" });
    });
    expect(h.demo.sources().at(-1)).toEqual({ scene: "file", path: "media/card.png" });
    expect(within(group()).getByText("card.png")).toBeInTheDocument();
    // your device's again: the phone's use watched, the core told
    await user.selectOptions(camera, "ask");
    expect(h.demo.watching()).toBe(true);
    expect(h.store.getState().phone?.options.camera).toBe("ask");
    // the configuration shows what Status does: one truth
    await user.click(screen.getByRole("button", { name: "Configuration" }));
    const config = screen.getByRole("region", { name: "Configuration" });
    expect(within(config).getByLabelText<HTMLSelectElement>("Camera input").value).toBe("demand");
  });

  it("change the microphone: your device's and back at once, a sound of the phone's own waiting for the restart", async () => {
    const h = await phone();
    const user = userEvent.setup();
    const mic = within(group()).getByRole<HTMLSelectElement>("combobox", { name: /^Microphone input/ });
    expect(mic.value).toBe("ask");
    expect([...mic.options].map((o) => o.textContent)).toEqual([
      "Ask when the phone uses it",
      "Test sound",
      "Sound file",
      "Silence",
    ]);
    // the test sound: what the phone started with under your device's, taken at once
    await user.selectOptions(mic, "builtin");
    expect(h.store.getState().phone?.options.mic_file).toBe("");
    expect(h.store.getState().pending.options).toEqual({});
    // a sound file: the session's own sound, read when the phone starts — the restart bar, here and on the stage
    await user.selectOptions(mic, "file");
    expect(h.deps.picked.at(-1)).toBe("mic");
    act(() => {
      h.store.getState().changeRunning({ mic_file: "media/hello.wav" });
    });
    expect(h.store.getState().pending.options).toEqual({ mic_file: "media/hello.wav" });
    expect(h.store.getState().phone?.options.mic_file).toBe("");
    expect(within(group()).getByRole("group", { name: "Restart needed" })).toHaveTextContent(
      "Restart to apply 1 change",
    );
    expect(within(group()).getByRole<HTMLSelectElement>("combobox", { name: /^Microphone input/ }).value).toBe("file");
    // back to the test sound: what it runs with, nothing waiting
    await user.selectOptions(within(group()).getByRole("combobox", { name: /^Microphone input/ }), "builtin");
    expect(h.store.getState().pending.options).toEqual({});
    expect(within(group()).queryByRole("group", { name: "Restart needed" })).toBeNull();
  });

  it("preview what the camera sees while Status shows it, and the level of what the phone hears", async () => {
    const h = await phone();
    const user = userEvent.setup();
    expect(h.demo.previewing()).toBe(true);
    // asked for at once, out of the row until there is a picture (an empty box would push the camera's choice aside)
    const preview = group().querySelector<HTMLCanvasElement>("[data-camera-preview]");
    if (preview === null) throw new Error("no preview");
    expect(preview).toHaveAttribute("data-camera-preview", "none");
    expect(preview).not.toBeVisible();
    act(() => {
      h.demo.emitPreview({ width: 2, height: 1, rgb: btoa("ÿ\u0000\u0000\u0000ÿ\u0000") });
    });
    expect(preview).toHaveAttribute("data-camera-preview", "2x1");
    expect(preview).toBeVisible();
    expect(within(group()).getByRole("img", { name: "What the camera sees" })).toBe(preview);
    // the level: none while the phone does not listen; the kit's level while it hears something
    expect(within(group()).queryByRole("meter", { name: "What the microphone hears" })).toBeNull();
    act(() => {
      h.demo.hear(16384);
    });
    await waitFor(() => {
      expect(
        Number(within(group()).getByRole("meter", { name: "What the microphone hears" }).getAttribute("aria-valuenow")),
      ).toBeCloseTo(0.9, 2);
    });
    // another section: no previews wanted
    await user.click(screen.getByRole("button", { name: "Logs" }));
    expect(h.demo.previewing()).toBe(false);
    expect(h.store.getState().preview).toBeNull();
  });

  it("is the microphone's alone on a phone with no camera, and no preview is asked for", async () => {
    const h = await phone();
    expect(h.demo.previewing()).toBe(true);
    const p = h.store.getState().phone;
    if (p === null) throw new Error("no phone");
    act(() => {
      h.store.setState({ phone: { ...p, face: { ...p.face, abilities: { ...p.face.abilities, camera: false } } } });
    });
    expect(within(group()).getByRole("heading", { name: "Microphone" })).toBeInTheDocument();
    expect(within(group()).getAllByRole("combobox")).toHaveLength(1);
    expect(within(group()).getByRole("combobox", { name: /^Microphone input/ })).toBeInTheDocument();
    expect(h.demo.previewing()).toBe(false);
  });

  it("on the desktop, keep its own answers, and ask the first time the phone uses this computer's camera", async () => {
    const h = await phone(true);
    const user = userEvent.setup();
    // the words are this computer's, the answers the app's own
    const access = within(group()).getByRole<HTMLSelectElement>("combobox", {
      name: "Camera access",
    });
    expect(access.value).toBe("");
    // the first use: the app's own question
    act(() => {
      h.demo.useMedia("camera", true);
    });
    const dialog = await screen.findByRole("alertdialog", { name: /use your camera\?$/ });
    expect(dialog).toHaveTextContent("Change it later in Status › Camera and microphone.");
    // each its own mark: the question's, and the answer's in Status
    expect(dialog).toHaveAttribute("data-media-question", "camera");
    expect(dialog).not.toHaveAttribute("data-media-access");
    expect(access.closest("[data-media-access]")).toHaveAttribute("data-media-access", "camera");
    await user.click(within(dialog).getByRole("button", { name: "Allow" }));
    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).toBeNull();
    });
    expect(h.store.getState().phone?.options.camera_access).toBe("allow");
    expect(within(group()).getByRole<HTMLSelectElement>("combobox", { name: "Camera access" }).value).toBe("allow");
    // changed here: kept at once
    await user.selectOptions(within(group()).getByRole("combobox", { name: "Camera access" }), "deny");
    expect(h.store.getState().phone?.options.camera_access).toBe("deny");
    expect(h.store.getState().pending.options).toEqual({});
  });
});

describe("the camera and microphone's words and pixels", () => {
  it("map the microphone's choices, the level's fill and a preview's pixels", () => {
    expect(["", "ask", "none", "live", "media/a.wav"].map(micValue)).toEqual([
      "builtin",
      "ask",
      "silence",
      "live",
      "file",
    ]);
    expect([0, 32, 16384, 32768].map((l) => Math.round(levelFill(l) * 100))).toEqual([0, 0, 90, 100]);
    expect([...previewPixels({ width: 1, height: 1, rgb: btoa("\u0001\u0002\u0003") })]).toEqual([1, 2, 3, 255]);
  });
});
