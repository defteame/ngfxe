// SPDX-License-Identifier: MPL-2.0
// The selected points' fields (`./PointFields.tsx`): position, kind, radius and handle typed as the canvas would change
// them, several points' shared values, a change the outline does not take said and not set, and the outline as JSON.

import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Skin5Point } from "@ngfxe/core";

import { OutlineText, ringOfText, ringText } from "./OutlineText";
import { PointFields } from "./PointFields";

/** Key 1's outline: four corners. */
const BOX: Skin5Point[] = [
  [100, 600],
  [180, 600],
  [180, 650],
  [100, 650],
];

/** A bar rounded at its right end. */
const BAR: Skin5Point[] = [
  [280, 20],
  [325, 20, 5],
  [325, 30, 5],
  [280, 30],
];

/** A smooth point between two corners. */
const BUMP: Skin5Point[] = [[0, 0], { at: [50, -10], in: [-20, 0], out: [20, 0], smooth: true }, [100, 0], [50, 40]];

function open(ring: Skin5Point[], selected: number[]) {
  const set = vi.fn<(ring: Skin5Point[], words: string, map: readonly number[]) => void>();
  const end = vi.fn();
  render(<PointFields ring={ring} selected={selected} set={set} end={end} />);
  return { set, end, user: userEvent.setup() };
}

const lastRing = (set: ReturnType<typeof open>["set"]) => set.mock.calls.at(-1)?.[0];

/** How far, in degrees, an in-handle is from pointing straight back along its out-handle. */
function degreesApart(hin: readonly number[], hout: readonly number[]): number {
  const [inX = 0, inY = 0] = hin;
  const [outX = 0, outY = 0] = hout;
  return (Math.abs(Math.atan2(inX * outY - inY * outX, -(inX * outX + inY * outY))) * 180) / Math.PI;
}

describe("the selected points' fields", () => {
  it("moves a point by its typed position", async () => {
    const { set, end, user } = open(BOX, [1]);
    expect(screen.getByRole("heading", { name: "Point 2" })).toBeInTheDocument();
    expect(screen.getByLabelText("Kind")).toHaveValue("corner");
    // each field named for the browser's scenes
    expect(screen.getByLabelText("Kind")).toHaveAttribute("data-field", "kind");
    expect(screen.getByLabelText("X")).toHaveAttribute("data-field", "x");
    const x = screen.getByLabelText("X");
    await user.clear(x);
    await user.type(x, "182.5");
    // nothing taken while it is typed: taken when the field is left, one step
    expect(set).not.toHaveBeenCalled();
    await user.tab();
    expect(lastRing(set)?.[1]).toEqual([182.5, 600]);
    expect(set.mock.calls.at(-1)?.[1]).toBe("move a point");
    expect(end).toHaveBeenCalledTimes(1);
  });

  it("switches a point's kind as the canvas does: a corner smooth by the rule, a smooth point a corner", async () => {
    const corner = open(BOX, [1]);
    await corner.user.selectOptions(screen.getByLabelText("Kind"), "smooth");
    const smooth = lastRing(corner.set)?.[1] as { at: number[]; in: number[]; out: number[]; smooth: boolean };
    expect(smooth.smooth).toBe(true);
    expect(smooth.at).toEqual([180, 600]);
    // the handles in line: opposite directions, within half a degree
    expect(degreesApart(smooth.in, smooth.out)).toBeLessThan(0.5);
  });

  it("makes a smooth point a corner, and types its handles while it is one, the other turning in line", async () => {
    const { set, user } = open(BUMP, [1]);
    const outY = screen.getByLabelText("Out y");
    await user.clear(outY);
    await user.type(outY, "10{Enter}");
    const p = lastRing(set)?.[1] as { in: [number, number]; out: [number, number] };
    expect(p.out).toEqual([20, 10]);
    // the in-handle turned to stay opposite within half a degree (its numbers in hundredths), its length kept (20)
    expect(degreesApart(p.in, p.out)).toBeLessThan(0.5);
    expect(Math.hypot(p.in[0], p.in[1])).toBeCloseTo(20, 1);
    await user.selectOptions(screen.getByLabelText("Kind"), "corner");
    expect(lastRing(set)?.[1]).toEqual([50, -10]);
  });

  it("types a rounded corner's radius, capped at what its two sides allow", async () => {
    const { set, user } = open(BAR, [1]);
    expect(screen.getByLabelText("Kind")).toHaveValue("rounded");
    const r = screen.getByLabelText("Radius");
    expect(r).toHaveValue("5");
    await user.clear(r);
    await user.type(r, "3{Enter}");
    expect(lastRing(set)?.[1]).toEqual([325, 20, 3]);
    await user.clear(r);
    await user.type(r, "50{Enter}");
    expect(lastRing(set)?.[1]).toEqual([325, 20, 5]);
  });

  it("refuses a radius beside a curve in words, setting nothing", async () => {
    const { set, user } = open(BUMP, [0]);
    await user.selectOptions(screen.getByLabelText("Kind"), "rounded");
    expect(screen.getByRole("status")).toHaveTextContent("A radius needs two straight sides");
    expect(set).not.toHaveBeenCalled();
  });

  it("shows several points' shared values, a value they do not share left empty, and gives a value typed to each", async () => {
    const { set, user } = open(BOX, [0, 1]);
    expect(screen.getByRole("heading", { name: "2 points" })).toBeInTheDocument();
    expect(screen.getByLabelText("Y")).toHaveValue("600");
    const x = screen.getByLabelText("X");
    expect(x).toHaveValue("");
    expect(x).toHaveAttribute("placeholder", "Mixed");
    await user.type(x, "90{Enter}");
    expect(lastRing(set)?.slice(0, 2)).toEqual([
      [90, 600],
      [90, 600],
    ]);
  });
});

describe("the outline as text", () => {
  it("reads a ring's text, refusing a point of no spelling and a ring of too few points", () => {
    expect(ringOfText(ringText(BUMP))).toEqual({ ring: BUMP });
    expect(ringOfText("[[0,0],[1,0]]")).toEqual({ error: "An outline has 3 to 256 points: this has 2." });
    expect(ringOfText('[[0,0],[1,0],{"at":[1,1],"bow":2}]')).toHaveProperty("error");
    expect(ringOfText("[[0,0],[1,0],[1]")).toHaveProperty("error");
  });

  it("takes the outline on Enter, and says why where it does not read", () => {
    const set = vi.fn();
    render(<OutlineText ring={BOX} set={set} end={vi.fn()} />);
    const field = screen.getByLabelText("Outline (JSON)");
    expect(field).toHaveAttribute("data-outline-json");
    fireEvent.change(field, { target: { value: "[[0,0],[1,0]]" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(screen.getByText("An outline has 3 to 256 points: this has 2.")).toBeInTheDocument();
    expect(set).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: "[[0,0],[10,0],[10,10,2]]" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(set).toHaveBeenCalledWith(
      [
        [0, 0],
        [10, 0],
        [10, 10, 2],
      ],
      "edit the outline as text",
    );
  });
});
