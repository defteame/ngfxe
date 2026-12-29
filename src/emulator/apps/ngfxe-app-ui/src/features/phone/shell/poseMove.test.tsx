// SPDX-License-Identifier: MPL-2.0
// The lid moved on a phone's page: the page shows the phone in its new position at once, and for a moment neither the
// phone nor the bar's Lid takes a press.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { act, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { runningPhone } from "../../../test/app";
import type { Harness } from "../../../test/harness";
import { page } from "../../../test/page";
import { CALM_MS } from "./useCalm";

const LID = "phone:communicator";
const MOCK = { tickMs: 20, skins: "communicator" } as const;

const at = (h: Harness) => h.store.getState().phone?.status.pose;
const calm = () => document.querySelector("[data-calm]");
const moved = async (h: Harness, to: number) => {
  act(() => {
    h.store.getState().setPose(to);
  });
  await waitFor(() => {
    expect(at(h)).toBe(to);
  });
};

describe("a phone opened or closed", () => {
  const animate = vi.fn();
  beforeEach(() => {
    animate.mockClear();
    Object.defineProperty(HTMLElement.prototype, "animate", { configurable: true, value: animate });
  });
  afterEach(() => {
    Reflect.deleteProperty(HTMLElement.prototype, "animate");
  });

  it("is shown in its new position with the frame that knows of it, without a movement", async () => {
    page(390, 844, true);
    const h = await runningPhone(LID, { mock: MOCK });
    expect(document.querySelector("[data-close-up]")).toBeNull();
    await moved(h, 1);
    expect(document.querySelector("[data-close-up]")).not.toBeNull();
    await moved(h, 0);
    expect(document.querySelector("[data-close-up]")).toBeNull();
    expect(animate).not.toHaveBeenCalled();
  });

  it("takes no press for a moment, both ways, and then again", async () => {
    const h = await runningPhone(LID, { mock: MOCK });
    expect(calm()).toBeNull();
    for (const to of [1, 0]) {
      await moved(h, to);
      const from = performance.now();
      const el = calm();
      expect(el?.querySelector("[data-stage-area]")).not.toBeNull();
      expect(el?.querySelector("[data-pose-switch]")).not.toBeNull();
      await waitFor(
        () => {
          expect(calm()).toBeNull();
        },
        { timeout: 3000 },
      );
      expect(performance.now() - from).toBeGreaterThan(CALM_MS / 2);
    }
  });

  it("takes none in the page's style sheet: neither the phone nor the bar's Lid is there for the pointer", () => {
    const sheet = readFileSync(join(import.meta.dirname, "..", "..", "..", "styles", "globals.css"), "utf8");
    expect(sheet).toMatch(
      /\[data-calm\] :is\(\[data-stage-area\], \[data-stage-area\] \*, \[data-pose-switch\]\) \{\s*pointer-events: none !important;/,
    );
    // what brings the bar back answers
    expect(sheet).toMatch(
      /\[data-calm\] \[data-stage-area\] :is\(\[data-bar-tab\], \[data-bar-tab\] \*\) \{\s*pointer-events: auto !important;/,
    );
  });
});
