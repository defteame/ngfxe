// SPDX-License-Identifier: MPL-2.0
// The phone's world in its configuration (`./WorldControls.tsx`, the form's Sensors section) and the compass's turn
// (`./TurnControl.tsx`): a row per setting the face lists, each Live; a running phone's change the machine's at once,
// kept with the phone once it settles; and the words each value is written in.

import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { DEMO_SENSORS } from "../../core/mock";
import type { Face, PhoneOptions } from "../../core/types";
import { defaultOptions } from "../../model/options/options";
import { sectionSummary } from "../../model/options/summary";
import { headingWords, temperatureWords } from "../../model/status/sensorWords";
import { SENSORS_KEPT_MS } from "../../store/phones";
import { guestRuns, renderIn, running, started } from "../../test/harness";
import { barFace } from "../../test/skins";
import {
  CALIBRATE_RATE,
  CALIBRATE_SPAN,
  CALIBRATE_STEP,
  CALIBRATE_TICK_MS,
  startTurn,
  stopTurn,
  turnProgress,
} from "./compassTurn";
import { ConfigForm } from "./ConfigForm";
import type { ConfigMode } from "./kinds";
import { TurnControl } from "./TurnControl";

/** A phone's face, sensing the 5140's world or nothing. */
function faceOf(sensors: boolean): Face {
  const f = barFace(128, 128, [], ["1", "2", "power"]);
  return sensors ? { ...f, sensors: DEMO_SENSORS } : f;
}

/** The form for a stopped (or new) phone that senses the world, its changes caught. */
async function form(mode: ConfigMode, options: Partial<PhoneOptions> = {}, sensors = true) {
  const h = await started();
  const changes: Partial<PhoneOptions>[] = [];
  renderIn(
    h,
    <TooltipProvider>
      <ConfigForm
        mode={mode}
        value={{ ...defaultOptions(), ...options }}
        onChange={(p) => changes.push(p)}
        dsp="hle"
        onDsp={() => undefined}
        face={faceOf(sensors)}
      />
    </TooltipProvider>,
  );
  return { h, changes };
}

afterEach(() => {
  stopTurn();
  vi.useRealTimers();
});

describe("the phone's world", () => {
  it("writes each value in plain words", () => {
    expect(headingWords(0)).toBe("0° N");
    expect(headingWords(900)).toBe("90° E");
    expect(headingWords(2250)).toBe("225° SW");
    expect(headingWords(3599)).toBe("0° N");
    expect(temperatureWords(250)).toBe("25.0 °C");
    expect(temperatureWords(-105)).toBe("-10.5 °C");
  });

  it("is a section of the configuration, a Live row a setting, the field folded, each move the options'", async () => {
    const { changes } = await form("stopped", { sensors: { temperature: 300 } });
    const section = document.querySelector<HTMLElement>('[data-config-section="sensors"]');
    if (!section) throw new Error("no Sensors section");
    const rows = [...section.querySelectorAll("[data-config-row]")];
    expect(rows.map((r) => r.querySelector("label, span")?.textContent)).toEqual([
      "Compass heading",
      "Magnetic field",
      "Temperature",
    ]);
    for (const r of rows) expect(r.querySelector('[data-slot="caption"]')).toBeNull();
    const heading = within(section).getByRole("slider", { name: "Compass heading" });
    const temperature = within(section).getByRole("slider", { name: "Temperature" });
    expect(heading.getAttribute("aria-valuetext")).toBe("0° N");
    expect(temperature.getAttribute("aria-valuetext")).toBe("30.0 °C");
    // the field folded under the field it is now: the Earth's, none set
    const fold = section.querySelector("[data-sensor-fold]");
    expect(fold?.querySelector("summary")?.textContent).toBe("The Earth's");
    expect(fold?.querySelector('[data-sensor="field"]')).not.toBeNull();
    fireEvent.change(heading, { target: { value: "900" } });
    expect(changes.at(-1)).toEqual({ sensors: { temperature: 300, heading: 900 } });
    // no turn where no phone runs
    expect(within(section).queryByRole("button", { name: "Turn the phone (calibrate)" })).toBeNull();
  });

  it("says its values in a line when closed, and is no section for a phone that senses nothing", async () => {
    await form("new", { sensors: { heading: 900, field: 300 } });
    const section = document.querySelector('[data-config-section="sensors"]');
    expect(section?.querySelector("[data-summary]")?.textContent).toBe("Compass: 90° · 300 mG field · 25 °C");
    expect(
      sectionSummary("sensors", defaultOptions(), "hle", {
        internet: null,
        relay: false,
        cover: false,
        popPort: false,
        glass: false,
        sensors: DEMO_SENSORS,
      }),
    ).toBe("Compass: 0° · Earth's field · 25 °C");
    document.body.innerHTML = "";
    await form("stopped", {}, false);
    expect(document.querySelector('[data-config-section="sensors"]')).toBeNull();
  });

  it("has the machine turn the phone two circles of its own time to calibrate, showing how far, and puts it back", async () => {
    // a phone held still: its time is the test's to move
    const h = await started({ tickMs: 20, compass: "calibrating", still: true });
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const key = h.store.getState().phone?.key ?? "";
    const command = vi.spyOn(h.core, "command");
    const sensed = () => command.mock.calls.map((c) => c[0]).filter((c) => c.cmd === "sensor");
    vi.useFakeTimers();
    renderIn(h, <TurnControl phone={key} from={100} label="Turn the phone (calibrate)" />);
    act(() => {
      screen.getByRole("button", { name: "Turn the phone (calibrate)" }).click();
    });
    // the machine turns it at the calibration's rate, on its own clock
    expect(sensed()).toEqual([{ cmd: "sensor", name: "turn", value: CALIBRATE_RATE }]);
    // a second of the phone's time at half real time: a second's turn, not two
    guestRuns(h, 1000, 2);
    const bar = screen.getByRole("progressbar", { name: "Turning the phone" });
    expect(bar.getAttribute("aria-valuetext")).toBe(`${String(Math.round((CALIBRATE_RATE * 100) / CALIBRATE_SPAN))} %`);
    // paused: no further
    act(() => {
      vi.advanceTimersByTime(CALIBRATE_TICK_MS * 10);
    });
    expect(bar.getAttribute("aria-valuetext")).toBe(`${String(Math.round((CALIBRATE_RATE * 100) / CALIBRATE_SPAN))} %`);
    guestRuns(h, (CALIBRATE_SPAN * 1000) / CALIBRATE_RATE);
    // two full circles: the turn stopped, the heading put back where it started, and the button again
    expect(sensed().slice(1)).toEqual([
      { cmd: "sensor", name: "turn", value: 0 },
      { cmd: "sensor", name: "heading", value: 100 },
    ]);
    // the demo's compass, calibrating, turned: it measures
    expect(h.store.getState().phone?.status.compass).toBe("measuring");
    act(() => {
      screen.getByRole("button", { name: "Turn the phone (calibrate)" }).click();
    });
    guestRuns(h, 300);
    act(() => {
      screen.getByRole("button", { name: "Stop" }).click();
    });
    act(() => {
      vi.advanceTimersByTime(CALIBRATE_TICK_MS * 10);
    });
    // stopped: the turn at 0 and the heading back, nothing after
    expect(sensed().slice(3)).toEqual([
      { cmd: "sensor", name: "turn", value: CALIBRATE_RATE },
      { cmd: "sensor", name: "turn", value: 0 },
      { cmd: "sensor", name: "heading", value: 100 },
    ]);
    expect(screen.getByRole("button", { name: "Turn the phone (calibrate)" })).not.toBeNull();
  });

  it("follows the machine's clock where it has one, the page's pace where none is read", () => {
    let guest: number | null = 5000;
    const turned = vi.fn();
    vi.useFakeTimers();
    startTurn("phone:c", 0, { heading: vi.fn(), turn: turned, clock: () => guest });
    vi.advanceTimersByTime(CALIBRATE_TICK_MS * 20);
    expect(turnProgress("phone:c")).toBe(0);
    guest = 6000;
    vi.advanceTimersByTime(CALIBRATE_TICK_MS);
    expect(turnProgress("phone:c")).toBeCloseTo(CALIBRATE_RATE / CALIBRATE_SPAN);
    // no clock to read: on at the page's pace from where it was
    guest = null;
    vi.advanceTimersByTime(CALIBRATE_TICK_MS);
    expect(turnProgress("phone:c")).toBeCloseTo((CALIBRATE_RATE + CALIBRATE_STEP) / CALIBRATE_SPAN);
    stopTurn();
    expect(turned.mock.calls).toEqual([[CALIBRATE_RATE], [0]]);
  });

  it("steps the heading itself where the phone's face lists no turn", () => {
    const sent = vi.fn();
    vi.useFakeTimers();
    startTurn("phone:c", 100, { heading: sent });
    vi.advanceTimersByTime(CALIBRATE_TICK_MS * 10);
    expect(sent).toHaveBeenLastCalledWith(100 + CALIBRATE_STEP * 10);
    vi.advanceTimersByTime(CALIBRATE_TICK_MS * Math.ceil(CALIBRATE_SPAN / CALIBRATE_STEP));
    expect(sent).toHaveBeenLastCalledWith(100);
    expect(turnProgress("phone:c")).toBeNull();
  });

  it("gives a running phone a change at once, and keeps it with the phone once it settles", async () => {
    const h = await started({ tickMs: 20, compass: "measuring" });
    await h.store.getState().powerOn("dies/ab12-0100/r3/final.nor");
    await running(h);
    const sent = vi.spyOn(h.core, "command");
    const kept = vi.spyOn(h.core, "remember");
    vi.useFakeTimers();
    h.store.getState().changeRunning({ sensors: { temperature: 370 } });
    h.store.getState().changeRunning({ sensors: { temperature: 375 } });
    expect(sent.mock.calls.map((c) => c[0])).toEqual([
      { cmd: "sensor", name: "temperature", value: 370 },
      { cmd: "sensor", name: "temperature", value: 375 },
    ]);
    expect(h.store.getState().phone?.options.sensors).toEqual({ temperature: 375 });
    expect(kept).not.toHaveBeenCalled();
    vi.advanceTimersByTime(SENSORS_KEPT_MS);
    expect(kept).toHaveBeenCalledTimes(1);
    expect(kept.mock.calls[0]?.[1].sensors).toEqual({ temperature: 375 });
  });
});
