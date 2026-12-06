// SPDX-License-Identifier: MPL-2.0
// The bars' heights: what the stage's room takes for them before a stage is laid out is what the bars draw, at every
// density.

import { afterEach, describe, expect, it } from "vitest";

import { invalidateTokens } from "@ngfxe/ui-kit/tokens";
import { BAR_HEIGHT, STATUS_STEPS, TOP_STEPS } from "./barHeights";
import { bars, stageRoom } from "./room";

/** The page at a density. */
function atDensity(density: "compact" | "comfortable") {
  document.documentElement.dataset.density = density;
  invalidateTokens();
}

afterEach(() => {
  delete document.documentElement.dataset.density;
  invalidateTokens();
});

/** What each bar draws, CSS pixels: the top bar 48, the status bar the small control's (32 at least), a phone's bar a
 *  control's, at each density. */
const DRAWN = {
  compact: { top: 48, bottom: 32, line: 32 },
  comfortable: { top: 48, bottom: 40, line: 44 },
} as const;

describe("the bars' heights", () => {
  it("are drawn by the lengths the room reads", () => {
    expect(BAR_HEIGHT.top).toContain(`var(--spacing)*${String(TOP_STEPS)}+`);
    expect(BAR_HEIGHT.status).toContain(`max(var(--spacing)*${String(STATUS_STEPS)},var(--spacing-control-sm))`);
    expect(BAR_HEIGHT.line).toContain("calc(var(--spacing-control)+");
  });

  for (const density of ["compact", "comfortable"] as const)
    it(`are the drawn ones in the room at the ${density} density`, () => {
      atDensity(density);
      const drawn = DRAWN[density];
      expect(bars()).toEqual(drawn);
      // the quote: a desktop's window less its two bars, a phone's less its bar
      expect(stageRoom({ width: 1280, height: 800, dpr: 1 }, false).height).toBe(800 - drawn.top - drawn.bottom);
      expect(stageRoom({ width: 390, height: 844, dpr: 3 }, false, undefined, "phone").height).toBe(844 - drawn.line);
    });
});
