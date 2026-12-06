// SPDX-License-Identifier: MPL-2.0
// What stands in a bar: a row of line tabs scrolling across, its edges fading and its chosen tab in its view (its own
// scroll, never the page's); the palette's hint, the one every bar draws, its key shown or not, under its icon alone as
// the bar's other icons are.

import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { PaletteHint } from "./palette-hint";
import { Tabs, TabsList, TabsTrigger } from "./tabs";

afterEach(cleanup);

/** A box's place in the window, CSS pixels, its left at `left` and `width` wide. */
const box = (left: number, width: number) => ({
  left,
  right: left + width,
  top: 0,
  bottom: 40,
  width,
  height: 40,
  x: left,
  y: 0,
  toJSON: () => ({}),
});

describe("line tabs", () => {
  it("fade at an edge past which more tabs lie, and bring the chosen one into their view", async () => {
    function Line({ value }: { value: string }) {
      return (
        <Tabs value={value}>
          <TabsList variant="line" aria-label="Sections">
            {["Phone", "Network", "Keyboard", "Logs"].map((t) => (
              <TabsTrigger key={t} value={t}>
                {t}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      );
    }
    const { rerender } = render(<Line value="Phone" />);
    const list = screen.getByRole("tablist");
    expect(list.className.split(/\s+/)).toContain("scroll-fade-x");
    // the row 200 px wide, each tab 100: Logs at 300-400 while the row has scrolled nowhere
    let scrolled = 0;
    Object.defineProperty(list, "scrollLeft", {
      get: () => scrolled,
      set: (v: number) => {
        scrolled = v;
      },
    });
    list.getBoundingClientRect = () => box(0, 200);
    const tabs = screen.getAllByRole("tab");
    tabs.forEach((t, i) => {
      t.getBoundingClientRect = () => box(i * 100 - list.scrollLeft, 100);
    });
    await act(async () => {
      rerender(<Line value="Logs" />);
      await Promise.resolve();
    });
    expect(list.scrollLeft).toBe(200);
    await act(async () => {
      rerender(<Line value="Network" />);
      await Promise.resolve();
    });
    expect(list.scrollLeft).toBe(100);
    await act(async () => {
      rerender(<Line value="Phone" />);
      await Promise.resolve();
    });
    expect(list.scrollLeft).toBe(0);
  });

  it("leave the other looks' rows as they are", () => {
    render(
      <Tabs value="a">
        <TabsList aria-label="Kinds">
          <TabsTrigger value="a">A</TabsTrigger>
        </TabsList>
      </Tabs>,
    );
    expect(screen.getByRole("tablist").className).not.toContain("scroll-fade-x");
  });
});

describe("the palette's hint", () => {
  it("shows its key where one is at hand, none under a finger alone", () => {
    render(<PaletteHint onOpen={() => undefined} keys="Ctrl+K" />);
    expect(document.querySelector("kbd")?.textContent).toBe("Ctrl+K");
    cleanup();
    render(<PaletteHint onOpen={() => undefined} keys="Ctrl+K" showKeys={false} />);
    expect(document.querySelector("kbd")).toBeNull();
    expect(screen.getByRole("button", { name: "Commands…" })).toBeTruthy();
  });

  it("drops its field's frame but keeps its tint where it is its icon alone, and reaches a target under a finger", () => {
    render(<PaletteHint onOpen={() => undefined} from="5xl" />);
    const hint = screen.getByRole("button", { name: /^Commands…/ }).className.split(/\s+/);
    expect(hint).toEqual(
      expect.arrayContaining([
        "@max-5xl:border-transparent",
        "@max-5xl:size-control-sm",
        "after:-inset-y-[calc(max(var(--spacing-hit),(var(--spacing-target)-var(--spacing-bar-field))/2)+1px)]",
      ]),
    );
    expect(hint).not.toContain("after:-inset-(--spacing-hit)");
    // its icon alone drawn as the bar's other icons: no fill at rest (a field's grey there read as a hover that
    // stuck), the ghost's hover and held steps over the bar
    expect(hint).toEqual(
      expect.arrayContaining([
        "@max-5xl:bg-transparent",
        "@max-5xl:not-disabled:hover:bg-hover",
        "@max-5xl:pressed:bg-pressed",
      ]),
    );
  });

  it("is a field of one height in both densities, by the bar's width or the page's", () => {
    render(<PaletteHint onOpen={() => undefined} from="page-3xl" />);
    const hint = screen.getByRole("button", { name: /^Commands…/ }).className.split(/\s+/);
    expect(hint).toEqual(expect.arrayContaining(["h-bar-field", "bg-tint", "@3xl/page:w-56"]));
    expect(hint).not.toContain("h-control-sm");
  });
});
