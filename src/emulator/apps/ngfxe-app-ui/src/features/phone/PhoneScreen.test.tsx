// SPDX-License-Identifier: MPL-2.0
// How often the running phone's view is drawn (`./PhoneScreen.tsx`): not at all while the phone is left alone, though it
// reports four times a second and prints its log; at once for a key or a light. And what does move with each report (the
// speed, the time, the steps, the log, the microphone's level), each still drawn where it is shown, without the view.

import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "../../app/App";
import type { MockOptions } from "../../core/mock";
import type { PhoneStatus } from "../../core/types";
import { MEDIA_GROUP } from "../../store/store";
import { advance, freeze, onTestsClock, runningOn, settled } from "../../test/clock";
import { handCore, renderIn, reportOf, setWindowWidth, started } from "../../test/harness";
import type * as View from "./PhoneView";
import { HEARD_MS } from "./sections/MediaInputs";
import type * as Scene from "./stage/SceneView";

/** How often the phone's view was drawn, and the phone on its stage. */
const drawn = vi.hoisted(() => ({ view: 0, scene: 0 }));
vi.mock("./PhoneView", async (original) => {
  const all = await original<typeof View>();
  const PhoneView: typeof all.PhoneView = (p) => {
    drawn.view += 1;
    return all.PhoneView(p);
  };
  return { ...all, PhoneView };
});
vi.mock("./stage/SceneView", async (original) => {
  const all = await original<typeof Scene>();
  const SceneView: typeof all.SceneView = (p) => {
    drawn.scene += 1;
    return all.SceneView(p);
  };
  return { ...all, SceneView };
});

onTestsClock();
afterEach(() => {
  setWindowWidth(1024, { resize: false });
});

/** The demo phone in the app on a computer's window, switched on ten seconds ago and left alone since, reporting four
 *  times a second as the core does; `says`: a report of the test's own, `prints`: lines of its log. */
async function atRest(mock: MockOptions = {}) {
  setWindowWidth(1440, { resize: false });
  freeze();
  const { core, emit } = handCore({ tickMs: 250, ...mock });
  const h = await started(undefined, core);
  renderIn(h, <App />);
  await settled(() => h.store.getState().powerOn("dies/ab12-0100/r3/final.nor"));
  await runningOn(h);
  await advance(10_000);
  const says = (now: Partial<PhoneStatus>) => {
    act(() => {
      emit("status", reportOf(h, now));
    });
  };
  const prints = async (...lines: string[]) => {
    act(() => {
      emit("log", lines);
    });
    // taken in at the next frame
    await advance(20);
  };
  return { h, core, emit, says, prints };
}

/** What the element `selector` finds says. */
const words = (selector: string) => document.querySelector(selector)?.textContent ?? "";

describe("the running phone's view", () => {
  it("isn't drawn within five seconds of a phone left alone, its reports and its log's lines coming", async () => {
    const { h } = await atRest({ checks: true });
    const { pulse, phoneLog } = h.store.getState();
    const before = { ...drawn };
    await advance(5_000);
    expect(h.store.getState().pulse.guest_ms).toBe(pulse.guest_ms + 5_000);
    expect(h.store.getState().phoneLog.length).toBeGreaterThan(phoneLog.length);
    expect(drawn).toEqual(before);
  });

  it("is drawn once for a report with another light in it, and at once for a key", async () => {
    const { says } = await atRest();
    const before = { ...drawn };
    says({ display_light: 40 });
    expect(drawn).toEqual({ view: before.view + 1, scene: before.scene + 1 });
    const five = screen.getByRole("button", { name: "5 jkl, Key 5" });
    fireEvent.pointerDown(five, { button: 0, pointerId: 1 });
    expect(five).toHaveAttribute("aria-pressed", "true");
    expect(drawn.scene).toBeGreaterThan(before.scene + 1);
    fireEvent.pointerUp(five, { button: 0, pointerId: 1 });
    expect(five).toHaveAttribute("aria-pressed", "false");
  });
});

describe("what moves with every report is drawn where it is shown, the view not", () => {
  it("the speed: in the status bar and the page's title", async () => {
    const { says } = await atRest();
    const before = { ...drawn };
    let now = performance.now();
    const clock = vi.spyOn(performance, "now").mockImplementation(() => now);
    /** Five seconds of reports at a speed: the bar has the last seconds'. */
    const runs = (speed_pct: number) => {
      for (let i = 0; i < 20; i++) {
        now += 250;
        says({ speed_pct });
      }
    };
    runs(63);
    expect(words("[data-speed]")).toContain("63 %");
    expect(document.title).toContain("63 %");
    runs(71);
    expect(words("[data-speed]")).toContain("71 %");
    expect(document.title).toContain("71 %");
    expect(drawn).toEqual(before);
    clock.mockRestore();
  });

  it("the time and the steps: in Status, and not in the status bar", async () => {
    const { h, says } = await atRest();
    act(() => {
      h.store.getState().setMenu(true, "status");
    });
    const before = { ...drawn };
    const status = screen.getByRole("region", { name: "Status" });
    for (const [guest_ms, steps, time, count] of [
      [3_725_000, 5_858_447_359, "01:02:05", "5,858,447,359"],
      [3_726_000, 5_884_447_359, "01:02:06", "5,884,447,359"],
    ] as const) {
      says({ guest_ms, steps });
      expect(status).toHaveTextContent(time);
      expect(status).toHaveTextContent(count);
      expect(words("[data-status-bar]")).toContain("100 %");
      expect(words("[data-status-bar]")).not.toMatch(/\d\d:\d\d|steps/);
    }
    expect(drawn).toEqual(before);
  });

  it("the log: in Logs, a host link's lines apart, and at the end of a failure's", async () => {
    const { h, emit, prints } = await atRest();
    act(() => {
      h.store.getState().setMenu(true, "logs");
    });
    const before = { ...drawn };
    await prints("a line of the phone's");
    expect(screen.getByRole("log")).toHaveTextContent("a line of the phone's");
    const link = "FBUS client 127.0.0.1:5555 connected at step 7";
    await prints(link);
    expect(screen.getByRole("region", { name: /link/ })).toHaveTextContent(link);
    expect(drawn).toEqual(before);
    act(() => {
      emit("log", ["the last line before the failure"]);
      emit("state", { panicked: "demo: stopped" });
    });
    const failure = await screen.findByRole("dialog");
    expect(within(failure).getByRole("region", { name: "Log" })).toHaveTextContent("the last line before the failure");
  });

  it("the microphone's level: in Status while the phone hears something", async () => {
    const { h, core } = await atRest();
    act(() => {
      h.store.getState().setMenu(true, "status", MEDIA_GROUP);
    });
    const level = () => screen.queryByRole("meter", { name: "What the microphone hears" });
    expect(level()).toBeNull();
    const before = { ...drawn };
    for (const [heard, shown] of [
      [16_384, 0.9],
      [1_638, 0.57],
    ] as const) {
      act(() => {
        core.hear(heard);
      });
      expect(Number(level()?.getAttribute("aria-valuenow"))).toBeCloseTo(shown, 2);
    }
    // silent: kept a moment, then gone
    act(() => {
      core.hear(0);
    });
    expect(level()).not.toBeNull();
    await advance(HEARD_MS);
    expect(level()).toBeNull();
    expect(drawn).toEqual(before);
  });
});
