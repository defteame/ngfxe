// SPDX-License-Identifier: MPL-2.0
// The compass's ask by the phone (`./CompassNote.tsx`): shown while the compass calibrates (the status's `compass`),
// gone once it measures and no turn runs.

import { act, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { CALIBRATE_RATE, CALIBRATE_SPAN, CALIBRATE_TICK_MS, stopTurn } from "../../configuration";
import type { MockOptions } from "../../../core/mock";
import { guestRuns, renderIn, running, started } from "../../../test/harness";
import { MediaNote } from "./MediaNote";
import { NoteStripContext } from "./NoteStrip";

/** The asks over the demo phone running with `compass`. */
async function asks(compass: MockOptions["compass"]) {
  const h = await started({ tickMs: 20, still: true, ...(compass ? { compass } : {}) });
  await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
  await running(h);
  renderIn(
    h,
    <NoteStripContext value={document.body.appendChild(document.createElement("div"))}>
      <MediaNote covered={false} onPressed={() => undefined} />
    </NoteStripContext>,
  );
  return h;
}

afterEach(() => {
  stopTurn();
  vi.useRealTimers();
});

describe("the compass's ask", () => {
  it("asks for a turn while the compass calibrates, turns it, and goes once it measures", async () => {
    const h = await asks("calibrating");
    const bar = screen.getByText("The phone asks to be turned");
    expect(bar).toHaveRole("status");
    vi.useFakeTimers();
    act(() => {
      screen.getByRole("button", { name: "Turn" }).click();
    });
    guestRuns(h, CALIBRATE_TICK_MS * 5);
    expect(screen.getByRole("progressbar", { name: "Turning the phone" })).not.toBeNull();
    expect(screen.getByRole("button", { name: "Stop" })).not.toBeNull();
    guestRuns(h, (CALIBRATE_SPAN * 1000) / CALIBRATE_RATE);
    expect(h.store.getState().phone?.status.compass).toBe("measuring");
    expect(screen.queryByText("The phone asks to be turned")).toBeNull();
  });

  it("is not there while the compass measures, nor on a phone without one", async () => {
    await asks("measuring");
    expect(screen.queryByText("The phone asks to be turned")).toBeNull();
    document.body.innerHTML = "";
    await asks(undefined);
    expect(screen.queryByText("The phone asks to be turned")).toBeNull();
  });
});
