// SPDX-License-Identifier: MPL-2.0
// The lid in the bar: in the accent colour and in full while nobody here has opened or closed a phone yet, as a closed
// one does not show that it opens, and while a letter typed on it waits for its keyboard; else one word, as the bar's
// other buttons. It is never filled. Pressed while the phone starts it waits until it runs, and shows so.

import { act, fireEvent, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { runningPhone } from "../../../test/app";
import { handCore, type Harness } from "../../../test/harness";

const LID = "phone:communicator";
const MOCK = { tickMs: 20, skins: "communicator" } as const;

const button = (): HTMLElement => {
  const el = document.querySelector<HTMLElement>("[data-pose-switch]");
  if (el === null) throw new Error("no button");
  return el;
};
/** Its word, and whether it stands out; it is quiet either way, in the accent colour then. */
const looks = () => {
  const told = button().hasAttribute("data-told");
  expect(button()).toHaveAttribute("data-variant", told ? "primary-ghost" : "ghost");
  return [button().textContent, told];
};

/** The phone in `pose`. */
async function to(h: Harness, pose: "open" | "closed"): Promise<void> {
  const phone = () => h.store.getState().phone;
  const at = phone()?.face.poses.findIndex((p) => p.id === pose) ?? -1;
  act(() => {
    h.store.getState().setPose(at);
  });
  await waitFor(() => {
    expect(phone()?.status.pose).toBe(at);
  });
}

describe("the bar's button of a phone that opens", () => {
  it("stands out until a phone was opened here, and never again", async () => {
    const h = await runningPhone(LID, { mock: MOCK });
    await to(h, "closed");
    act(() => {
      h.store.setState({ used: {} });
    });
    expect(looks()).toEqual(["Open lid", true]);
    expect(button()).toHaveAttribute("aria-keyshortcuts", "F8");
    const sign = button().querySelector("svg")?.innerHTML;
    fireEvent.click(button());
    await waitFor(() => {
      expect(button()).toHaveAccessibleName("Close lid");
    });
    expect(looks()).toEqual(["Lid", false]);
    // one sign, open or closed
    expect(button().querySelector("svg")?.innerHTML).toBe(sign);
    await to(h, "closed");
    expect(looks()).toEqual(["Lid", false]);
  });

  it("stands out again while a letter typed on the closed phone says to open it", async () => {
    const h = await runningPhone(LID, { mock: MOCK });
    act(() => {
      h.store.setState({ used: { opened: true } });
    });
    await to(h, "closed");
    expect(looks()).toEqual(["Lid", false]);
    fireEvent.keyDown(document.body, { code: "KeyQ", key: "q" });
    fireEvent.keyUp(document.body, { code: "KeyQ", key: "q" });
    await waitFor(() => {
      expect(looks()).toEqual(["Open lid", true]);
    });
  });

  it("is pressed while the phone starts, and moves the lid as it runs; a second press takes it back", async () => {
    const { core, emit } = handCore(MOCK);
    const h = await runningPhone(LID, { mock: MOCK, core });
    await to(h, "closed");
    const says = (state: "opening" | "running") => {
      act(() => {
        emit("state", state);
      });
    };
    const at = () => h.store.getState().phone?.pose ?? 0;
    const closed = at();
    says("opening");
    fireEvent.click(button());
    expect(button()).toHaveAttribute("aria-pressed", "true");
    // the grey of a held button, no chosen one's hue
    expect(button().className).toContain("aria-pressed:overlay-pressed");
    expect(button().className).not.toMatch(/aria-pressed:(bg-selected|text-primary|shadow-\[)/);
    fireEvent.click(button());
    expect(button()).not.toHaveAttribute("aria-pressed");
    says("running");
    expect(h.store.getState().phone?.poseWaits ?? null).toBeNull();
    says("opening");
    fireEvent.click(button());
    expect(at()).toBe(closed);
    says("running");
    await waitFor(() => {
      expect(button()).toHaveAccessibleName("Close lid");
    });
    expect(button()).not.toHaveAttribute("aria-pressed");
    expect(at()).not.toBe(closed);
  });
});
