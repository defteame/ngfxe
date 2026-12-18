// SPDX-License-Identifier: MPL-2.0
// The kit's motion: a sliding panel present while shown and while it leaves (gone at once without an animation, at its
// end with one), still when first drawn, leaving as an overlay where it gives its room back at once; a panel's content
// fading in when what it shows changes, not on first draw or re-render; the mark under the current button, hidden with
// none current, moving only once placed; a part stowed in its own box (slid or faded, inert); a turned chevron; a box
// eased from its old place (`flip`).

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { flip, motionMs, Reveal, SlideMark, SlidePanel, Stow, Turn, usePresence } from "./motion";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function Panel({ open, exit = "in-place" }: { open: boolean; exit?: "in-place" | "overlay" }) {
  const p = usePresence(open);
  return p.present ? (
    <SlidePanel presence={p} exit={exit} data-testid="panel">
      <p>Actions</p>
    </SlidePanel>
  ) : null;
}

const inner = () => screen.getByTestId("panel").firstElementChild as HTMLElement;

describe("the kit's motion", () => {
  it("draws a panel shown at first where it stands, slides it in when shown again, out before it goes", () => {
    const { rerender } = render(<Panel open />);
    // its box clips the slide and never scrolls: what is brought into view is its scroller's to scroll
    expect(screen.getByTestId("panel").className).toContain("overflow-clip");
    expect(screen.getByTestId("panel").className).not.toContain("overflow-hidden");
    // first drawn: no motion
    expect(inner().getAttribute("data-state")).toBe("open");
    expect(inner().className).not.toContain("slide-in-from-left");
    // hidden: no animation to play here (a test's page has none): gone at once
    rerender(<Panel open={false} />);
    expect(screen.queryByTestId("panel")).toBeNull();
    // shown again: it slides in
    rerender(<Panel open />);
    expect(inner().className).toContain("data-[state=open]:slide-in-from-left");
    expect(inner().hasAttribute("inert")).toBe(false);
  });

  it("keeps a leaving panel, inert, until its animation ends", () => {
    const { rerender } = render(<Panel open />);
    const running = [{ playState: "running" }] as unknown as Animation[];
    vi.spyOn(HTMLElement.prototype, "getAnimations").mockReturnValue(running);
    rerender(<Panel open={false} />);
    expect(inner().getAttribute("data-state")).toBe("closed");
    expect(inner().hasAttribute("inert")).toBe(true);
    expect(inner().className).toContain("data-[state=closed]:slide-out-to-left");
    act(() => {
      fireEvent.animationEnd(inner());
    });
    expect(screen.queryByTestId("panel")).toBeNull();
  });

  it("leaves as an overlay where it gives its room back at once: where it stood, over what takes its place", () => {
    const { rerender } = render(<Panel open exit="overlay" />);
    expect(screen.getByTestId("panel").style.position).toBe("");
    const running = [{ playState: "running" }] as unknown as Animation[];
    vi.spyOn(HTMLElement.prototype, "getAnimations").mockReturnValue(running);
    rerender(<Panel open={false} exit="overlay" />);
    const panel = screen.getByTestId("panel");
    expect(panel.hasAttribute("data-leaving")).toBe(true);
    expect(panel.style.position).toBe("absolute");
    expect(panel.style.width).not.toBe("");
    act(() => {
      fireEvent.animationEnd(inner());
    });
    expect(screen.queryByTestId("panel")).toBeNull();
  });

  it("brings a body in when what it shows changes, never as it is first drawn nor at a re-render", () => {
    const { rerender } = render(<Reveal id="actions">Actions</Reveal>);
    const first = screen.getByText("Actions");
    expect(first.getAttribute("data-slot")).toBe("reveal");
    expect(first.className).not.toContain("fade-in-0");
    rerender(<Reveal id="actions">Actions again</Reveal>);
    expect(screen.getByText("Actions again")).toBe(first);
    rerender(<Reveal id="snapshots">Snapshots</Reveal>);
    const next = screen.getByText("Snapshots");
    expect(next).not.toBe(first);
    expect(next.className).toContain("fade-in-0");
  });

  it("marks the current button, and none where none is current", async () => {
    render(
      <nav className="relative">
        <SlideMark />
        <button type="button">One</button>
        <button type="button" aria-current="true">
          Two
        </button>
      </nav>,
    );
    const mark = document.querySelector<HTMLElement>('[data-slot="slide-mark"]');
    if (mark === null) throw new Error("no mark");
    expect(mark.getAttribute("aria-hidden")).toBe("true");
    expect(mark.hidden).toBe(false);
    // navigation takes no hue: the neutral fill (a step a dark rail shows: the tokens' `STEPS` hold it), and no line
    const classes = mark.className.split(/\s+/);
    expect(classes).toContain("bg-nav-current");
    expect(classes.filter((c) => /selected|primary|shadow|border/.test(c))).toEqual([]);
    expect(mark.style.transform).toMatch(/^translate\(/);
    // placed without motion; its motion on from the frames after
    expect(mark.hasAttribute("data-placed")).toBe(false);
    await act(async () => {
      await new Promise((ok) => setTimeout(ok, 80));
    });
    expect(mark.hasAttribute("data-placed")).toBe(true);
    // none current: the mark hidden (its observer answers the change, in a frame's own time)
    await act(async () => {
      screen.getByRole("button", { name: "Two" }).removeAttribute("aria-current");
      await new Promise((ok) => setTimeout(ok, 80));
    });
    expect(mark.hidden).toBe(true);
  });

  it("stows a part in its own box: slid out of it, or faded towards its edge, inert while away", () => {
    const { rerender } = render(
      <Stow shown data-testid="stow">
        <button type="button">View</button>
      </Stow>,
    );
    const stow = screen.getByTestId("stow");
    const face = stow.firstElementChild as HTMLElement;
    // clipped, and never scrolled by what is brought into view in it
    expect(stow.className).toContain("overflow-clip");
    expect(face.hasAttribute("inert")).toBe(false);
    expect(face.className).not.toContain("translate-y-full");
    rerender(
      <Stow shown={false} data-testid="stow">
        <button type="button">View</button>
      </Stow>,
    );
    expect(screen.getByTestId("stow")).toBe(stow);
    expect(face.hasAttribute("inert")).toBe(true);
    expect(face.className).toContain("translate-y-full");
    rerender(
      <Stow shown={false} away="fade" edge="right" data-testid="stow">
        <button type="button">View</button>
      </Stow>,
    );
    expect(stow.className).not.toContain("overflow-clip");
    expect(face.className).toContain("opacity-0");
    expect(face.className).toContain("translate-x-2");
  });

  it("turns an icon half round while turned", () => {
    const { rerender } = render(<Turn turned={false}>⌄</Turn>);
    const turn = document.querySelector<HTMLElement>('[data-slot="turn"]');
    expect(turn?.hasAttribute("data-turned")).toBe(false);
    rerender(<Turn turned>⌄</Turn>);
    expect(turn?.hasAttribute("data-turned")).toBe(true);
  });

  it("eases a box from where it stood on the size token, and not at all where it is 0", () => {
    const el = document.createElement("div");
    const animate = vi.fn(() => ({}) as Animation);
    el.animate = animate;
    el.getBoundingClientRect = () => new DOMRect(200, 100, 400, 800);
    document.documentElement.style.setProperty("--dur-size", "220ms");
    expect(motionMs("--dur-size")).toBe(220);
    flip(el, new DOMRect(100, 100, 200, 400));
    expect(animate).toHaveBeenCalledWith(
      [
        { transformOrigin: "0 0", transform: "translate(-100px, 0px) scale(0.5)" },
        { transformOrigin: "0 0", transform: "none" },
      ],
      expect.objectContaining({ duration: 220 }),
    );
    document.documentElement.style.setProperty("--dur-size", "0ms");
    expect(flip(el, new DOMRect(0, 0, 10, 10))).toBeNull();
    document.documentElement.style.removeProperty("--dur-size");
  });
});
