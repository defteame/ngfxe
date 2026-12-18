// SPDX-License-Identifier: MPL-2.0
// The demo core's check of a key map (`./mockKeymap.ts`), as the core's reader (`ngfxe_app_model::keymap`) judges one:
// nothing to say of the built-in map on a phone that lacks some of its keys, a note for a person's own line.

import { describe, expect, it } from "vitest";

import { builtinKeymapText } from "./builtinKeymaps";
import { checkDemoKeymap } from "./mockKeymap";

describe("the demo core's check of a key map", () => {
  it("says nothing of the built-in map's lines for keys the phone lacks, and notes a person's own", async () => {
    const builtIn = await builtinKeymapText();
    const phone = ["1", "lsk"];
    const untouched = checkDemoKeymap(builtIn, phone, builtIn);
    expect([untouched.errors, untouched.notes]).toEqual([[], []]);
    // the lines for the keys it has
    expect(untouched.bound).toBe(5);
    const theirs = checkDemoKeymap(`${builtIn}\n[keys]\nV = select\nQ = warp\n`, phone, builtIn);
    expect(theirs.notes).toHaveLength(1);
    expect(theirs.notes[0]).toMatch(/^line \d+: 'select' is not a key of this phone: the line is left out$/);
    expect(theirs.errors).toHaveLength(1);
    expect(theirs.errors[0]).toContain("'warp' is not a key of this phone");
  });
});
