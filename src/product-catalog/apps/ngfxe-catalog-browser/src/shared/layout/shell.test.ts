// SPDX-License-Identifier: MPL-2.0
// Tests the shells: which one a window and a pointer ask for, and where the facets and the side panel stand.
import { describe, expect, it } from "vitest";

import type { Layout } from "@ngfxe/ui-kit/layout";

import { shellLayout } from "./shell.ts";

const MOUSE: Layout["pointer"] = { fine: true, coarse: false, hover: true };
const FINGER: Layout["pointer"] = { fine: false, coarse: true, hover: false };

/** A window `width` wide under a pointer, its class as the kit's media give it. */
function at(width: number, pointer: Layout["pointer"]) {
  const layout: Layout = {
    density: pointer.fine && width >= 1024 ? "compact" : "comfortable",
    pointer,
    viewport: width < 640 ? "phone" : "large",
    orientation: "landscape",
  };
  return shellLayout(layout, width);
}

describe("the shell", () => {
  it.each([
    [390, FINGER, { shell: "phone", facets: "sheet", panel: "sheet", finger: true }],
    [820, MOUSE, { shell: "desktop", facets: "sheet", panel: "sheet", finger: false }],
    [820, FINGER, { shell: "tablet", facets: "sheet", panel: "sheet", finger: true }],
    [1024, MOUSE, { shell: "desktop", facets: "dock", panel: "sheet", finger: false }],
    [1366, FINGER, { shell: "tablet", facets: "dock", panel: "dock", finger: true }],
    [1920, MOUSE, { shell: "desktop", facets: "dock", panel: "dock", finger: false }],
  ] as const)("%i px under %o", (width, pointer, want) => {
    expect(at(width, pointer)).toEqual(want);
  });

  it("docks nothing in the phone's shell, however wide its window", () => {
    const phone: Layout = { density: "comfortable", pointer: FINGER, viewport: "phone", orientation: "landscape" };
    expect(shellLayout(phone, 1100)).toMatchObject({ shell: "phone", facets: "sheet", panel: "sheet" });
  });

  it("a tablet with a trackpad is the desktop's", () => {
    expect(at(1024, { fine: true, coarse: true, hover: true }).shell).toBe("desktop");
  });
});
