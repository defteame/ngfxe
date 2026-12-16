// SPDX-License-Identifier: MPL-2.0
// The frame's shade on the glass goes with *Realistic LCD*: left out with it off, kept with it on and on a colour phone.

import { describe, expect, it } from "vitest";

import type { SkinOutline } from "../../core/types";
import { barFace, monoFace } from "../../test/skins";
import { shadeMask } from "./shade";

/** A window of the picture: its outline's drawing (the chords are the hit test's, not used here). */
const outlineOf = (d: string): SkinOutline => ({ d, chords: [] });

const view = {
  size: [400, 300] as [number, number],
  shade: [outlineOf("M 10 10 L 90 10 L 90 60 L 10 60 Z"), outlineOf("M 5 5 C 1 2 3 4 5 6 Z")],
};

/** The SVG a mask carries. */
const svgOf = (mask: string) => decodeURIComponent(/^url\("data:image\/svg\+xml,(.*)"\)$/.exec(mask)?.[1] ?? "");

describe("the frame's shade on the glass", () => {
  it("is left out of the picture with Realistic LCD off: every window it shades masked away, the rest kept", () => {
    const mask = shadeMask(monoFace(), view, false);
    expect(mask).not.toBeNull();
    const svg = svgOf(mask ?? "");
    expect(svg).toContain('viewBox="0 0 400 300"');
    expect(svg).toContain('<rect width="400" height="300" fill="white"/>');
    expect(svg).toContain(
      '<g fill="black" stroke="black" stroke-width="2" stroke-linejoin="round"><path d="M 10 10 L 90 10 L 90 60 L 10 60 Z"/><path d="M 5 5 C 1 2 3 4 5 6 Z"/></g>',
    );
  });

  it("is kept with Realistic LCD on", () => {
    expect(shadeMask(monoFace(), view, true)).toBeNull();
  });

  it("is kept on a colour phone, which has no such option, and where the picture shades no glass", () => {
    expect(shadeMask(barFace(), view, false)).toBeNull();
    expect(shadeMask(monoFace(), { size: view.size }, false)).toBeNull();
    expect(shadeMask(monoFace(), { size: view.size, shade: [] }, false)).toBeNull();
  });
});
