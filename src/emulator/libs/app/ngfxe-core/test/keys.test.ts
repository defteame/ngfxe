// SPDX-License-Identifier: MPL-2.0
// The page's twin of the key tap's rule, held to the Rust rule edge by edge: the cases `cargo xtask gen ts` writes from
// ngfxe_app_proto::protocol::verdict, replayed through ../src/keys.ts.

import { describe, expect, it } from "vitest";

import cases from "../src/generated/tap-cases.json" with { type: "json" };
import type { KeyBindings, KeyVerdict } from "../src/generated/protocol.ts";
import { KEY_CODES, MODS, WEB_DEFAULT_KEYS } from "../src/generated/protocol.ts";
import { Held, modifierOf, shortcutOf, targetOf, verdict } from "../src/keys.ts";

interface Step {
  code: string;
  down: boolean;
  repeat: boolean;
  text_focus: boolean;
  expect: KeyVerdict;
}

interface Case {
  name: string;
  macos: boolean;
  phone: boolean;
  steps: Step[];
}

const file = cases as unknown as { bindings: { default: KeyBindings; macos: KeyBindings }; cases: Case[] };

describe("the tap's rule, as the Rust has it", () => {
  it("has cases to replay", () => {
    expect(file.cases.length).toBeGreaterThanOrEqual(8);
  });

  for (const c of file.cases) {
    it(c.name, () => {
      const b = c.macos ? file.bindings.macos : file.bindings.default;
      const held = new Held();
      for (const [i, s] of c.steps.entries()) {
        const got = verdict(b, held, s.code, s.down, s.repeat, c.phone, s.text_focus);
        expect(got, `step ${i}: ${s.code} ${s.down ? "down" : "up"}`).toEqual(s.expect);
      }
    });
  }
});

describe("the rule's parts", () => {
  it("names the modifiers, each side apart, and forgets them", () => {
    expect(modifierOf("ShiftRight")).toBe(MODS.shift);
    expect(modifierOf("MetaLeft")).toBe(MODS.meta);
    expect(modifierOf("KeyA")).toBe(0);
    const h = new Held();
    h.edge("ControlLeft", true);
    h.edge("ShiftLeft", true);
    h.edge("KeyA", true);
    expect(h.mods()).toBe(MODS.ctrl | MODS.shift);
    h.edge("ShiftRight", true);
    h.edge("ShiftLeft", false);
    expect(h.mods()).toBe(MODS.ctrl | MODS.shift);
    h.clear();
    expect(h.mods()).toBe(0);
  });

  it("looks keys up as the key map does", () => {
    expect(targetOf(WEB_DEFAULT_KEYS, "NumpadMultiply", 0)).toBe("*");
    expect(targetOf(WEB_DEFAULT_KEYS, "Digit5", MODS.shift)).toBe("5");
    expect(targetOf(WEB_DEFAULT_KEYS, "Digit5", MODS.ctrl)).toBeNull();
    expect(targetOf(WEB_DEFAULT_KEYS, "Escape", 0)).toBeNull();
    expect(shortcutOf(WEB_DEFAULT_KEYS, "KeyS", MODS.ctrl)).toBe("save");
    const mac = { ...WEB_DEFAULT_KEYS, macos: true };
    expect(shortcutOf(mac, "KeyS", MODS.meta)).toBe("save");
    expect(shortcutOf(mac, "KeyS", MODS.ctrl)).toBeNull();
    expect(KEY_CODES).toContain("NumpadMultiply");
    expect(KEY_CODES).not.toContain("Unidentified");
  });
});
