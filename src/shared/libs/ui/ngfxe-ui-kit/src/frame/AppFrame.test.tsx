// SPDX-License-Identifier: MPL-2.0
// The app's frame: each slot where it stands, the bars in their rows or away, slid off and inert, without a row, and the
// bottom bar's end standing beside it; what is in a corner over all of them; every
// safe area kept free by the stage or a bar, whatever the frame is made of; the frame never scrolls.

import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { AppFrame, type AppFrameProps } from "./AppFrame";

afterEach(cleanup);

const frame = (away = false, side: AppFrameProps["side"] = null) => (
  <AppFrame
    away={away}
    top={<header>Top</header>}
    start={<nav>Rail</nav>}
    stage={<main>Stage</main>}
    bottom={<footer>Bottom</footer>}
    bottomEnd={<button type="button">Toggle</button>}
    side={side}
    overlays={<div role="dialog">Sheet</div>}
    data-shell="desktop"
  />
);

const SLIDE = ["transition-transform", "duration-(--dur-size)", "ease-(--ease-out)"];
const holder = (at: "top" | "bottom" | "side") => document.querySelector<HTMLElement>(`[data-bars="${at}"]`);

describe("the app's frame", () => {
  it("lays its slots out: the bars in their rows, the start beside the stage, the bottom's end beside the bar", () => {
    render(frame());
    const root = document.querySelector<HTMLElement>('[data-slot="app-frame"]');
    expect(root?.dataset.shell).toBe("desktop");
    expect(root?.className).toContain("grid-rows-[auto_minmax(0,1fr)_auto]");
    // clipped, not hidden: a hidden box is still scrolled by a focus or a script, a clipped one never
    expect(root?.className.split(/\s+/)).toContain("overflow-clip");
    expect(root?.className.split(/\s+/)).not.toContain("overflow-hidden");
    const middle = document.querySelector('[data-slot="app-frame-middle"]');
    expect([...(middle?.children ?? [])].map((e) => e.tagName)).toEqual(["NAV", "MAIN"]);
    expect(holder("top")?.className).not.toContain("absolute");
    expect(screen.getByRole("button", { name: "Toggle" }).parentElement?.dataset.slot).toBe("app-frame-bottom");
    expect(screen.getByRole("dialog").textContent).toBe("Sheet");
  });

  it("slides its bars off the window, inert and without their rows, and back into them", () => {
    const { rerender } = render(frame());
    const root = document.querySelector<HTMLElement>('[data-slot="app-frame"]');
    const [top, bottom] = [holder("top"), holder("bottom")];
    for (let i = 0; i < 2; i++) {
      rerender(frame(true));
      expect(root?.className).toContain("grid-rows-[minmax(0,1fr)]");
      expect(root?.dataset.barsAway).toBe("");
      expect(top?.className.split(/\s+/)).toEqual(expect.arrayContaining(["absolute", "-translate-y-full"]));
      expect(bottom?.className.split(/\s+/)).toEqual(expect.arrayContaining(["absolute", "translate-y-full"]));
      expect([top?.hasAttribute("inert"), bottom?.hasAttribute("inert")]).toEqual([true, true]);
      rerender(frame());
      expect(root?.className).toContain("grid-rows-[auto_minmax(0,1fr)_auto]");
      expect(root?.dataset.barsAway).toBeUndefined();
      expect([holder("top"), holder("bottom")]).toEqual([top, bottom]);
      for (const was of [top, bottom]) {
        expect(was?.hasAttribute("inert")).toBe(false);
        expect(was?.className.split(/\s+/)).toEqual(SLIDE);
      }
    }
  });

  it.each(["left", "right"] as const)("stands a bar along its %s side as high as itself, there or away", (at) => {
    const side = { at, bar: <footer className="w-11">Side</footer> };
    const { rerender } = render(frame(false, side));
    const middle = document.querySelector('[data-slot="app-frame-middle"]');
    for (const away of [false, true, false, true]) {
      rerender(frame(away, side));
      const has = holder("side")?.className.split(/\s+/);
      if (away)
        // over the stage it is one of its holder's: a bar whose parts all stand absolute has no height of its own
        expect(has).toEqual(
          expect.arrayContaining([
            "absolute",
            "inset-y-0",
            "flex",
            `${at}-0`,
            at === "left" ? "-translate-x-full" : "translate-x-full",
          ]),
        );
      // in its row the bar is stretched to the page's foot
      else expect(has).toEqual(["flex", ...SLIDE, "-mb-(--safe-bottom)", "shrink-0"]);
      expect(holder("side")?.hasAttribute("inert")).toBe(away);
      // the stage ends above the safe area at the foot either way
      expect(middle?.className.split(/\s+/)).toEqual(expect.arrayContaining(["flex", "pb-(--safe-bottom)"]));
    }
  });

  it("has no top row where there is no top bar", () => {
    render(<AppFrame stage={<main>Stage</main>} bottom={<footer>Bar</footer>} />);
    expect(document.querySelector<HTMLElement>('[data-slot="app-frame"]')?.className).toContain(
      "grid-rows-[minmax(0,1fr)_auto]",
    );
  });

  it("has what hides the bars over them and the stage, the same element whichever way they stand", () => {
    const at = (away: boolean) => (
      <AppFrame away={away} stage={<main />} bottom={<footer />} corner={<button type="button">Bars</button>} />
    );
    const { rerender } = render(at(false));
    const corner = screen.getByRole("button", { name: "Bars" });
    expect(corner.parentElement?.dataset.slot).toBe("app-frame");
    for (const away of [true, false]) {
      rerender(at(away));
      expect(screen.getByRole("button", { name: "Bars" })).toBe(corner);
    }
  });

  it("keeps the stage out of every safe area that no bar stands in, whatever the frame is made of", () => {
    const EDGES = ["top", "right", "bottom", "left"] as const;
    for (const away of [false, true])
      for (const top of [<header key="t" />, undefined])
        for (const start of [<nav key="s" />, undefined])
          for (const side of [null, { at: "left", bar: <footer /> }, { at: "right", bar: <footer /> }] as const) {
            const { container, unmount } = render(
              <AppFrame
                away={away}
                top={top}
                start={start}
                stage={<main />}
                side={side}
                bottom={side === null ? <footer /> : null}
              />,
            );
            const middle = container.querySelector('[data-slot="app-frame-middle"]')?.className.split(/\s+/) ?? [];
            const own = EDGES.filter((e) => middle.includes(`p${e.charAt(0)}-(--safe-${e})`));
            // a bar in its row has its own edge's, and a menu at the start the left one's
            const held = {
              top: !away && top !== undefined,
              right: !away && side?.at === "right",
              bottom: !away && side === null,
              left: start !== undefined || (!away && side?.at === "left"),
            };
            expect([away, held, own]).toEqual([away, held, EDGES.filter((e) => !held[e])]);
            unmount();
          }
  });
});
