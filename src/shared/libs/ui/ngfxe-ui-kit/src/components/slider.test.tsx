// SPDX-License-Identifier: MPL-2.0
// A slider under a finger on a touch screen: a finger that sets off across it scrolls and changes nothing; one that
// moves along it past the slop slides it; a tap puts the value there; the mouse as the input's own press. A value
// slider's words: written beside it and said for it, as it moves and as a value comes from outside.

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { PercentSlider, Slider, ValueSlider } from "./slider";
import { SLOP_PX } from "../tap";

afterEach(cleanup);

/** A slider 0–100 laid out 216 px wide at the page's left (16 px of it a thumb's), as a touch screen's CSS has it:
 *  its pointers let through to its ground. */
function slider() {
  const seen: string[] = [];
  render(
    <Slider
      aria-label="Strength"
      min={0}
      max={100}
      step={1}
      defaultValue={50}
      onInput={(e) => seen.push(`input ${e.currentTarget.value}`)}
      onChange={() => {
        /* React's onChange is the platform's input: told above */
      }}
    />,
  );
  const input = screen.getByRole<HTMLInputElement>("slider", { name: "Strength" });
  input.style.pointerEvents = "none";
  input.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 216,
    height: 44,
    right: 216,
    bottom: 44,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  });
  input.addEventListener("change", () => seen.push(`change ${input.value}`));
  const ground = input.parentElement;
  if (!ground) throw new Error("no ground round the slider");
  return { input, ground, seen };
}

const finger = (x: number, y: number) => ({ pointerId: 4, pointerType: "touch", button: 0, clientX: x, clientY: y });

describe("a slider's ground on a touch screen", () => {
  it("changes nothing for a finger that sets off across it (the list's scroll)", () => {
    const { input, ground, seen } = slider();
    fireEvent.pointerDown(ground, finger(180, 20));
    fireEvent.pointerMove(ground, finger(182, 20 - SLOP_PX - 6));
    fireEvent.pointerCancel(ground, finger(182, -40));
    expect(input.value).toBe("50");
    expect(seen).toEqual([]);
  });

  it("slides along with a finger that moves along it past the slop, and settles where it lifts", () => {
    const { input, ground, seen } = slider();
    fireEvent.pointerDown(ground, finger(108, 20));
    fireEvent.pointerMove(ground, finger(108 + SLOP_PX / 2, 21));
    expect(seen).toEqual([]);
    fireEvent.pointerMove(ground, finger(160, 22));
    fireEvent.pointerMove(ground, finger(208, 24));
    fireEvent.pointerUp(ground, finger(208, 24));
    expect(input.value).toBe("100");
    expect(seen.at(-1)).toBe("change 100");
    expect(seen.filter((s) => s.startsWith("input")).length).toBeGreaterThan(0);
  });

  it("puts the value at a finger's tap", () => {
    const { input, ground, seen } = slider();
    fireEvent.pointerDown(ground, finger(8, 20));
    fireEvent.pointerUp(ground, finger(8, 21));
    expect(input.value).toBe("0");
    expect(seen).toEqual(["input 0", "change 0"]);
  });

  it("takes the mouse at its press, as the input's own", () => {
    const { input, ground, seen } = slider();
    fireEvent.pointerDown(ground, { pointerId: 1, pointerType: "mouse", button: 0, clientX: 208, clientY: 20 });
    expect(input.value).toBe("100");
    fireEvent.pointerUp(ground, { pointerId: 1, pointerType: "mouse", button: 0, clientX: 208, clientY: 20 });
    expect(seen).toEqual(["input 100", "change 100"]);
  });

  it("leaves the pointers to the input where it takes them itself (no touch screen)", () => {
    const { input, ground, seen } = slider();
    input.style.pointerEvents = "";
    fireEvent.pointerDown(ground, finger(8, 20));
    fireEvent.pointerUp(ground, finger(8, 20));
    expect(input.value).toBe("50");
    expect(seen).toEqual([]);
  });
});

/** Decibels as written (the minus sign's own character) and as said. */
const dbWords = (v: number) => `${v < 0 ? "−" : ""}${Math.abs(v)} dB`;
const dbSpoken = (v: number) => `${v < 0 ? "minus " : ""}${Math.abs(v)} decibels`;

describe("a value slider", () => {
  it("writes its value in its words and says it in its spoken ones, as it moves and as a value comes from outside", () => {
    const live: number[] = [];
    const kept: number[] = [];
    const level = (value: number) => (
      <ValueSlider
        id="level"
        label="Level"
        value={value}
        min={-30}
        max={0}
        step={1}
        mark={-10}
        words={dbWords}
        spoken={dbSpoken}
        onLive={(v) => live.push(v)}
        onCommit={(v) => kept.push(v)}
      />
    );
    const { rerender } = render(level(-10));
    const input = screen.getByRole<HTMLInputElement>("slider", { name: "Level" });
    expect([input.min, input.max, input.step, input.value]).toEqual(["-30", "0", "1", "-10"]);
    expect(input.getAttribute("aria-valuetext")).toBe("minus 10 decibels");
    const out = screen.getByText("−10 dB");
    expect(out.tagName).toBe("OUTPUT");
    expect(document.querySelector("#level-marks option")?.getAttribute("value")).toBe("-10");
    // moved: written and said at once, told as live, not kept
    fireEvent.input(input, { target: { value: "-24" } });
    expect([out.textContent, input.getAttribute("aria-valuetext"), live, kept]).toEqual([
      "−24 dB",
      "minus 24 decibels",
      [-24],
      [],
    ]);
    // settled: kept
    fireEvent.change(input, { target: { value: "-24" } });
    expect(kept).toEqual([-24]);
    // a value from outside: on the input, and beside it, nothing told
    rerender(level(0));
    expect([input.value, out.textContent, input.getAttribute("aria-valuetext")]).toEqual(["0", "0 dB", "0 decibels"]);
    expect([live, kept]).toEqual([[-24], [-24]]);
  });

  it("says its words where it has no spoken ones; a share as a percentage, its input in hundredths", () => {
    const kept: number[] = [];
    render(<PercentSlider id="strength" label="Strength" value={1.2} onCommit={(v) => kept.push(v)} />);
    const input = screen.getByRole<HTMLInputElement>("slider", { name: "Strength" });
    expect([input.min, input.max, input.step, input.value]).toEqual(["0", "200", "5", "120"]);
    expect(input.getAttribute("aria-valuetext")).toBe("120 %");
    expect(screen.getByText("120 %").tagName).toBe("OUTPUT");
    expect(document.querySelector("#strength-marks option")?.getAttribute("value")).toBe("100");
    fireEvent.input(input, { target: { value: "35" } });
    fireEvent.change(input, { target: { value: "35" } });
    expect([input.getAttribute("aria-valuetext"), kept]).toEqual(["35 %", [0.35]]);
  });
});
