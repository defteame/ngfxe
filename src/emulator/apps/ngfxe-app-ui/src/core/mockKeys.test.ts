// SPDX-License-Identifier: MPL-2.0
// What the computer's keys press on the demo core's phones, by the built-in key map: a line for a key or an act that a
// phone lacks is no line there, as a core reads the map for its phone.

import { afterEach, describe, expect, it } from "vitest";

import { WEB_DEFAULT_KEYS } from "@ngfxe/core";
import { type Harness, runningStore } from "../test/harness";

let h: Harness | null = null;

afterEach(() => {
  h?.store.getState().stop(true);
  h?.core.dispose();
  h = null;
});

/** The phone's keys down with the computer's `codes` held, pressed one after another. */
function downWith(at: Harness, ...codes: string[]): string[] {
  const edge = (code: string, down: boolean) => at.core.keyboard({ code, down, repeat: false, textFocus: false });
  codes.forEach((code) => edge(code, true));
  const { face, status } = at.store.getState().phone ?? {};
  const down = (status?.keys_down ?? []).map((k) => face?.names[k] ?? "");
  codes.toReversed().forEach((code) => edge(code, false));
  return down;
}

describe("the demo core's keys", () => {
  it("with Shift an arrow is the arrow on a phone that marks no text", async () => {
    h = await runningStore("phone:everyday");
    expect(h.store.getState().phone?.face.names).not.toContain("edit");
    for (const way of ["Up", "Down", "Left", "Right"])
      expect(downWith(h, "ShiftLeft", `Arrow${way}`)).toEqual([way.toLowerCase()]);
    expect(downWith(h, "KeyE")).toEqual([]);
  });

  it("the bindings that it reports are its phone's: none for a key that it lacks", async () => {
    h = await runningStore("phone:everyday");
    const { phone, keymap } = h.store.getState();
    const targets = Object.keys(keymap?.bindings ?? {});
    expect(targets.length).toBeGreaterThan(10);
    expect(targets.filter((name) => phone?.face.names.includes(name) !== true)).toEqual([]);
    expect(keymap?.bound).toBeLessThan(WEB_DEFAULT_KEYS.keys.length);
  });
});
