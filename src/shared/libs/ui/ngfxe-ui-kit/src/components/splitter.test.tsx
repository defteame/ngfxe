// SPDX-License-Identifier: MPL-2.0
// A splitter: a focusable separator with its orientation, its size and its bounds; dragged by a pointer (held to its
// bounds, the pane after it growing as it moves back); the arrow keys along it a step (Shift: four), the other arrows
// left to the page, Home and End to its bounds; a double-click asking for the usual size.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { compile } from "tailwindcss";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Splitter } from "./splitter";

afterEach(cleanup);

/** A splitter over a size of its own, starting at `start`, between 200 and 400. */
function Sized({
  start = 300,
  orientation = "vertical",
  pane = "before",
  onReset,
}: {
  start?: number;
  orientation?: "vertical" | "horizontal";
  pane?: "before" | "after";
  onReset?: () => void;
}) {
  const [size, setSize] = useState(start);
  return (
    <Splitter
      label="Resize the list"
      orientation={orientation}
      pane={pane}
      value={size}
      min={200}
      max={400}
      onChange={setSize}
      {...(onReset === undefined ? {} : { onReset })}
    />
  );
}

const require = createRequire(import.meta.url);
const utilities = require.resolve("tailwindcss/utilities.css");

/** The CSS Tailwind writes for `classes` (its utilities alone), its whitespace made single. */
async function css(classes: string): Promise<string> {
  const c = await compile('@import "tailwindcss/utilities";', {
    base: ".",
    loadStylesheet: (_id: string, base: string) =>
      Promise.resolve({ path: utilities, base, content: readFileSync(utilities, "utf8") }),
  });
  return c.build(classes.split(/\s+/)).replace(/\s+/g, " ");
}

/** The splitter on the page. */
const splitter = () => screen.getByRole("separator", { name: "Resize the list" });

/** A mouse's press, move and release at x (and y). */
const at = (x: number, y = 0) => ({ pointerId: 1, pointerType: "mouse", button: 0, clientX: x, clientY: y });

describe("a splitter", () => {
  it("is a focusable separator with its orientation, its size and its bounds", () => {
    render(<Sized />);
    const s = splitter();
    expect(s.getAttribute("tabindex")).toBe("0");
    expect(s.getAttribute("aria-orientation")).toBe("vertical");
    expect(s.getAttribute("aria-valuenow")).toBe("300");
    expect(s.getAttribute("aria-valuemin")).toBe("200");
    expect(s.getAttribute("aria-valuemax")).toBe("400");
  });

  it("follows a pointer's drag, held to its bounds", () => {
    render(<Sized />);
    const s = splitter();
    fireEvent.pointerDown(s, at(500));
    fireEvent.pointerMove(s, at(540));
    expect(s.getAttribute("aria-valuenow")).toBe("340");
    expect(s.hasAttribute("data-dragging")).toBe(true);
    fireEvent.pointerMove(s, at(900));
    expect(s.getAttribute("aria-valuenow")).toBe("400");
    fireEvent.pointerMove(s, at(100));
    expect(s.getAttribute("aria-valuenow")).toBe("200");
    fireEvent.pointerUp(s, at(100));
    expect(s.hasAttribute("data-dragging")).toBe(false);
    // let go: a move moves nothing
    fireEvent.pointerMove(s, at(500));
    expect(s.getAttribute("aria-valuenow")).toBe("200");
  });

  it("grows the pane after it as it moves back, and follows a vertical drag where it lies across", () => {
    render(<Sized pane="after" orientation="horizontal" />);
    const s = splitter();
    expect(s.getAttribute("aria-orientation")).toBe("horizontal");
    fireEvent.pointerDown(s, at(0, 500));
    fireEvent.pointerMove(s, at(80, 460));
    expect(s.getAttribute("aria-valuenow")).toBe("340");
    fireEvent.pointerUp(s, at(80, 460));
  });

  it("moves a step by the arrows along it, four with Shift, to its bounds by Home and End", () => {
    render(<Sized />);
    const s = splitter();
    fireEvent.keyDown(s, { key: "ArrowRight" });
    expect(s.getAttribute("aria-valuenow")).toBe("316");
    fireEvent.keyDown(s, { key: "ArrowLeft", shiftKey: true });
    expect(s.getAttribute("aria-valuenow")).toBe("252");
    fireEvent.keyDown(s, { key: "End" });
    expect(s.getAttribute("aria-valuenow")).toBe("400");
    fireEvent.keyDown(s, { key: "Home" });
    expect(s.getAttribute("aria-valuenow")).toBe("200");
    // the arrows across it are the page's
    const across = fireEvent.keyDown(s, { key: "ArrowDown" });
    expect(across).toBe(true);
    expect(s.getAttribute("aria-valuenow")).toBe("200");
  });

  it("moves the other way for the pane after it, by the arrows up and down where it lies across", () => {
    render(<Sized pane="after" orientation="horizontal" />);
    const s = splitter();
    fireEvent.keyDown(s, { key: "ArrowUp" });
    expect(s.getAttribute("aria-valuenow")).toBe("316");
    fireEvent.keyDown(s, { key: "ArrowDown" });
    expect(s.getAttribute("aria-valuenow")).toBe("300");
  });

  it("asks for the usual size back on a double-click", () => {
    const onReset = vi.fn();
    render(<Sized onReset={onReset} />);
    fireEvent.doubleClick(splitter());
    expect(onReset).toHaveBeenCalledTimes(1);
  });

  it("is hit 8 px wide under a fine pointer, a finger's target where a finger can touch", async () => {
    render(<Sized />);
    const out = await css(splitter().className);
    // `--spacing-hit` is 0 under a fine pointer alone: the band is then two spacings (8 px)
    expect(out).toContain(
      "width: max(calc(var(--spacing) * 2), min(var(--spacing-target), 1000 * var(--spacing-hit)))",
    );
    expect(out).toContain("cursor: col-resize");
  });
});
