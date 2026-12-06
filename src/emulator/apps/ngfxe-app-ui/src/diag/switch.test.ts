// SPDX-License-Identifier: MPL-2.0
// The diagnostics collector's switch (`../../build/diag.ts`'s `diagOn`), apart from the themes' shape: unset, the
// collector is on the development server and in the development shape, never in the release's; `NGFXE_UI_DIAG=on` puts
// it beside a page of any shape (`xtask web build --diag`); any other value is refused.

import { describe, expect, it } from "vitest";

import { DIAG_VARIABLE, diagOn } from "../../build/diag.ts";

describe("the diagnostics collector's switch", () => {
  it("unset, stands where it stood: the development server and the development shape, not the release's", () => {
    expect(diagOn("serve", {})).toBe(true);
    expect(diagOn("build", {})).toBe(false);
    expect(diagOn("build", { NGFXE_UI_THEMES: "default" })).toBe(false);
    expect(diagOn("build", { NGFXE_UI_THEMES: "all" })).toBe(true);
    expect(diagOn("serve", { NGFXE_UI_THEMES: "all" })).toBe(true);
    // empty is unset, as the themes' variable's empty is
    expect(diagOn("build", { [DIAG_VARIABLE]: "" })).toBe(false);
    expect(diagOn("build", { [DIAG_VARIABLE]: "", NGFXE_UI_THEMES: "all" })).toBe(true);
  });

  it("on, puts the collector beside a page of any shape", () => {
    expect(diagOn("build", { [DIAG_VARIABLE]: "on" })).toBe(true);
    expect(diagOn("build", { [DIAG_VARIABLE]: "on", NGFXE_UI_THEMES: "default" })).toBe(true);
    expect(diagOn("serve", { [DIAG_VARIABLE]: "on", NGFXE_UI_THEMES: "default" })).toBe(true);
  });

  it("refuses a value of another kind", () => {
    expect(() => diagOn("build", { [DIAG_VARIABLE]: "yes" })).toThrow(/NGFXE_UI_DIAG=yes/);
    expect(DIAG_VARIABLE).toBe("NGFXE_UI_DIAG");
  });
});
