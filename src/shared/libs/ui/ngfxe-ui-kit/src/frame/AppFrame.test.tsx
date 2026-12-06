// SPDX-License-Identifier: MPL-2.0
// The app's frame: each slot where it stands, the bars in their rows or over the stage — away there, slid off and inert,
// the stage the same box — and the bottom bar's end standing beside it; the frame never scrolls.

import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { AppFrame } from "./AppFrame";

afterEach(cleanup);

const frame = (bars: "in" | "over", away = false) => (
  <AppFrame
    bars={bars}
    away={away}
    top={<header>Top</header>}
    start={<nav>Rail</nav>}
    stage={<main>Stage</main>}
    bottom={<footer>Bottom</footer>}
    bottomEnd={<button type="button">Toggle</button>}
    overlays={<div role="dialog">Sheet</div>}
    data-shell="desktop"
  />
);

const holder = (at: "top" | "bottom") => document.querySelector<HTMLElement>(`[data-bars="${at}"]`);

describe("the app's frame", () => {
  it("lays its slots out: the bars in their rows, the start beside the stage, the bottom's end beside the bar", () => {
    render(frame("in"));
    const root = document.querySelector<HTMLElement>('[data-slot="app-frame"]');
    expect(root?.dataset.shell).toBe("desktop");
    expect(root?.className).toContain("grid-rows-[auto_minmax(0,1fr)_auto]");
    // clipped, not hidden: a hidden box is still scrolled by a focus or a script, a clipped one never
    expect(root?.className.split(/\s+/)).toContain("overflow-clip");
    expect(root?.className.split(/\s+/)).not.toContain("overflow-hidden");
    const middle = document.querySelector('[data-slot="app-frame-middle"]');
    expect([...(middle?.children ?? [])].map((e) => e.tagName)).toEqual(["NAV", "MAIN"]);
    expect(holder("top")?.className).toContain("contents");
    expect(screen.getByRole("button", { name: "Toggle" }).parentElement?.dataset.slot).toBe("app-frame-bottom");
    expect(screen.getByRole("dialog").textContent).toBe("Sheet");
  });

  it("stands its bars over the stage, sliding them off and inert while away", () => {
    const { rerender } = render(frame("over"));
    const root = document.querySelector<HTMLElement>('[data-slot="app-frame"]');
    expect(root?.className).toContain("grid-rows-[minmax(0,1fr)]");
    expect(holder("top")?.className).toContain("absolute");
    expect(holder("top")?.hasAttribute("inert")).toBe(false);
    rerender(frame("over", true));
    expect(holder("top")?.className).toContain("-translate-y-full");
    expect(holder("bottom")?.className).toContain("translate-y-full");
    expect(holder("top")?.hasAttribute("inert")).toBe(true);
    expect(holder("bottom")?.hasAttribute("inert")).toBe(true);
    // away has no say over bars in their rows
    rerender(frame("in", true));
    expect(holder("bottom")?.hasAttribute("inert")).toBe(false);
  });

  it("has no top row where there is no top bar", () => {
    render(<AppFrame stage={<main>Stage</main>} bottom={<footer>Bar</footer>} />);
    expect(document.querySelector<HTMLElement>('[data-slot="app-frame"]')?.className).toContain(
      "grid-rows-[minmax(0,1fr)_auto]",
    );
  });
});
