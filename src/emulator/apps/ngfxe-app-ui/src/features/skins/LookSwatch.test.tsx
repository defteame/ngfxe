// SPDX-License-Identifier: MPL-2.0
// A look's dot: its swatch's colour where it names one, a neutral fill where it names none, the same size and edge
// either way.

import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { LookSwatch } from "./LookSwatch";

describe("a look's dot", () => {
  it("is its swatch's colour, or a neutral fill of the same size and edge where it names none", () => {
    const { container, rerender } = render(<LookSwatch swatch={[0x15, 0x7e, 0xc0]} />);
    const dot = () => container.querySelector("[data-look-swatch]");
    expect(dot()).toHaveAttribute("data-look-swatch", "#157ec0");
    expect(dot()).toHaveStyle({ backgroundColor: "#157ec0" });
    expect(dot()).not.toHaveClass("bg-muted");
    const colouredClass = dot()?.className ?? "";
    rerender(<LookSwatch swatch={null} />);
    expect(dot()).toHaveAttribute("data-look-swatch", "none");
    expect(dot()).toHaveClass("bg-muted", "size-2.5", "rounded-full", "ring-1");
    expect(dot()?.getAttribute("style")).toBeNull();
    expect(dot()?.className).toBe(`${colouredClass} bg-muted`);
    expect(dot()).toHaveAttribute("aria-hidden", "true");
  });
});
