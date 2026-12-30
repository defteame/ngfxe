// SPDX-License-Identifier: MPL-2.0
// The page's twin of the key tap's rule, held to the Rust rule edge by edge: the cases `cargo xtask gen ts` writes from
// ngfxe_app_proto::protocol::verdict, replayed through ../src/keys.ts.

import { describe, expect, it } from "vitest";

import cases from "../src/generated/tap-cases.json" with { type: "json" };
import type { Face, KeyBindings, KeyVerdict } from "../src/generated/protocol.ts";
import { KEY_CODES, MODS, WEB_DEFAULT_KEYS } from "../src/generated/protocol.ts";
import { EVERY_KEY_FACE } from "../src/key-faces.ts";
import { Held, modifierOf, reachedOn, shortcutOf, targetOf, verdict } from "../src/keys.ts";
import { ACCENT, bringsCtrl, characterOf, keyboardOn } from "../src/typing.ts";
import type { Keyboard } from "../src/typing.ts";
import layouts from "./keyboard-layouts.json" with { type: "json" };

interface Step {
  code: string;
  down: boolean;
  repeat: boolean;
  text_focus: boolean;
  /** The character it types, on the file's keyboard. */
  typed?: string;
  expect: KeyVerdict;
}

interface Case {
  name: string;
  macos: boolean;
  phone: boolean;
  /** The phone has a keyboard, and a person reaches it. */
  keyboard: boolean;
  steps: Step[];
}

const file = cases as unknown as {
  bindings: { default: KeyBindings; macos: KeyBindings };
  keyboard: Keyboard;
  cases: Case[];
};

describe("the tap's rule, as the Rust has it", () => {
  it("has cases to replay", () => {
    expect(file.cases.length).toBeGreaterThanOrEqual(8);
  });

  for (const c of file.cases) {
    it(c.name, () => {
      const b = c.macos ? file.bindings.macos : file.bindings.default;
      const held = new Held();
      // a phone with a keyboard, or with number keys
      const reached = (name: string) => c.keyboard || name.length === 1 || name === "plus";
      const phone = c.phone ? reached : null;
      for (const [i, s] of c.steps.entries()) {
        const keyboard = c.keyboard ? file.keyboard : null;
        const got = verdict(b, held, s.code, s.down, s.repeat, phone, s.text_focus, keyboard, s.typed);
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
    const keypad = (code: string, mods: number) => targetOf(WEB_DEFAULT_KEYS, code, mods, () => false);
    expect(keypad("NumpadMultiply", 0)).toBe("*");
    expect(keypad("Digit5", MODS.shift)).toBe("5");
    expect(keypad("Digit5", MODS.ctrl)).toBeNull();
    expect(keypad("Escape", 0)).toBeNull();
    expect(shortcutOf(WEB_DEFAULT_KEYS, "KeyS", MODS.ctrl)).toBe("save");
    const mac = { ...WEB_DEFAULT_KEYS, macos: true };
    expect(shortcutOf(mac, "KeyS", MODS.meta)).toBe("save");
    expect(shortcutOf(mac, "KeyS", MODS.ctrl)).toBeNull();
    expect(KEY_CODES).toContain("NumpadMultiply");
    expect(KEY_CODES).not.toContain("Unidentified");
  });

  it("asks a keyboard's lines first, where a person reaches their keys", () => {
    const pose = (id: string, keys: number[]) => ({
      id,
      title: id,
      sensed: true,
      hold: "upright" as const,
      displays: [],
      keys,
      next: [],
    });
    const phone = {
      names: ["5", "kb-5", "kb-c", "charger"],
      kinds: ["press", "press", "press", "plug"] as Face["kinds"],
      poses: [pose("open", [1, 2]), pose("closed", [0])],
    };
    const at = (code: string, mods: number, pose?: number) =>
      targetOf(WEB_DEFAULT_KEYS, code, mods, reachedOn(phone, pose));
    expect([at("Digit5", 0), at("Digit5", 0, 0), at("Digit5", MODS.shift), at("Digit5", 0, 1)]).toEqual([
      "kb-5",
      "kb-5",
      "kb-5",
      "5",
    ]);
    // a letter is the keyboard's alone
    expect([at("KeyC", 0, 0), at("KeyC", 0, 1), at("KeyQ", 0, 0)]).toEqual(["kb-c", null, null]);
    // a plug is reached in every position, and on a phone of one position each key it has
    expect([0, 1].map((p) => reachedOn(phone, p)("charger"))).toEqual([true, true]);
    const flat = reachedOn({ ...phone, poses: [] }, undefined);
    expect(["5", "kb-5", "kb-tab"].map(flat)).toEqual([true, true, false]);
  });

  it("lets a person's own line go before the character", () => {
    const { keyboard } = file;
    const press = (own: boolean) => {
      const keys = WEB_DEFAULT_KEYS.keys.map((k) =>
        k.code === "KeyA" && k.keyboard === true ? { ...k, target: "kb-q", ...(own && { own }) } : k,
      );
      return verdict({ ...WEB_DEFAULT_KEYS, keys }, new Held(), "KeyA", true, false, () => true, false, keyboard, "@");
    };
    const key = { cmd: "key", code: "KeyA", mods: 0, down: true, repeat: false };
    expect(press(true)).toEqual({ prevent: true, shortcut: null, send: [key] });
    expect(press(false)).toEqual({ prevent: true, shortcut: null, send: [{ ...key, typed: "@" }] });
  });

  it("leaves a letter to a person's own line for it on number keys too, a closed phone's cover among them", () => {
    const line = { code: "KeyQ", mods: 0, target: "send", text: "Q", own: true };
    const mine = { ...WEB_DEFAULT_KEYS, keys: [...WEB_DEFAULT_KEYS.keys, line] };
    const faces = EVERY_KEY_FACE.map((f) => ({ ...f, poses: f.poses ?? [] })).filter((f) => f.names.includes("5"));
    const closed = faces.filter((f) => f.poses.length > 0);
    expect([faces.length >= 15, closed.length]).toEqual([true, 1]);
    for (const f of faces.filter((f) => f.names.includes("send"))) {
      const at = f.poses.findIndex((p) => p.id === "closed");
      const reached = reachedOn(f, at < 0 ? undefined : at);
      const press = (b: KeyBindings) => verdict(b, new Held(), "KeyQ", true, false, reached, false, null, "q");
      const send = [{ cmd: "key", code: "KeyQ", mods: 0, down: true, repeat: false }];
      expect(press(mine), f.product).toEqual({ prevent: true, shortcut: null, send });
      // without it the letter presses nothing, and the page says where letters are typed
      expect(press(WEB_DEFAULT_KEYS), f.product).toMatchObject({ lacks: "q" });
    }
  });
});

/** A key event's fields that tell what it types. */
function typing(
  key: string,
  held: { altKey?: boolean; altGr?: boolean; ctrlKey?: boolean; code?: string } = {},
): KeyboardEvent {
  const { altKey = false, altGr = false, ctrlKey = false, code = "KeyA" } = held;
  return {
    code,
    key,
    altKey,
    ctrlKey,
    getModifierState: (m: string) => m === "AltGraph" && altGr,
  } as unknown as KeyboardEvent;
}

describe("the character of a key", () => {
  it("is what the key types, and none for a key that types none", () => {
    const of = (key: string, held = {}, mac = false) => characterOf(typing(key, held), mac);
    expect([of("a"), of("Й"), of("€"), of(" "), of("😀")]).toEqual(["a", "Й", "€", " ", "😀"]);
    expect([of("Enter"), of("F1"), of("Shift"), of("Unidentified"), of("")]).toEqual(Array(5).fill(undefined));
    expect(of("Dead")).toBe(ACCENT);
  });

  it("is none with an Alt that isn't the layout's way to it", () => {
    const of = (held: object, mac: boolean) => characterOf(typing("@", held), mac);
    expect(of({ altKey: true }, false)).toBeUndefined();
    expect(of({ altKey: true, altGr: true }, false)).toBe("@");
    expect(of({ altKey: true }, true)).toBe("@");
    expect(of({ altKey: true, ctrlKey: true }, true)).toBeUndefined();
    expect(of({ altKey: true, ctrlKey: true, altGr: true }, false)).toBe("@");
  });

  it("knows the Ctrl that Windows presses with AltGr", () => {
    const alt = (key: string, code = "AltRight") => typing(key, { code });
    expect(bringsCtrl(alt("AltGraph"), "Win32")).toBe(true);
    expect(bringsCtrl(alt("AltGraph"), "Linux x86_64")).toBe(false);
    expect(bringsCtrl(alt("Alt"), "Win32")).toBe(false);
    expect(bringsCtrl(alt("AltGraph", "KeyQ"), "Win32")).toBe(false);
  });
});

describe("every phone's keys", () => {
  const phones = EVERY_KEY_FACE.map((f) => ({ ...f, poses: f.poses ?? [] }));

  it("type their figures, * and # from every computer's layout on a phone with number keys, and nothing else with Shift", () => {
    const plain = phones.filter((f) => f.typing === undefined && f.names.includes("5"));
    expect(plain.length).toBeGreaterThanOrEqual(14);
    for (const f of plain) {
      expect(keyboardOn(f, undefined), f.product).toBeNull();
      const reached = reachedOn(f, undefined);
      for (const [layout, keys] of Object.entries(layouts)) {
        for (const [code, signs] of Object.entries(keys as Record<string, string[]>)) {
          for (const [level, sign] of signs.entries()) {
            if (sign === "Dead") continue;
            const held = new Held();
            const shift = level === 1;
            if (shift) held.edge("ShiftLeft", true);
            const v = verdict(WEB_DEFAULT_KEYS, held, code, true, false, reached, false, null, sign);
            const says = `${f.product}, ${layout}: ${sign}`;
            expect(v.prevent, says).toBe(true);
            if (/[0-9*#]/.test(sign)) expect([v.lacks, v.send], says).toMatchObject([undefined, [{ typed: sign }]]);
            else if (shift && sign !== "+" && sign !== " ") expect(v.lacks, says).toBe(sign);
          }
        }
      }
    }
  });

  it("type each sign the phone has, from every computer's layout, while a person reaches its keyboard", () => {
    const phone = phones.find((f) => f.typing !== undefined);
    if (phone?.typing === undefined) throw new Error("no phone with a keyboard");
    const own = new Set(
      phone.typing.keys.flatMap((k) => [k.alone, k.shift, ...Array.from(k.third ?? ""), ...Array.from(k.both ?? "")]),
    );
    const [open, closed] = ["open", "closed"].map((id) => (code: string, mods: number, character: string) => {
      const pose = phone.poses.findIndex((p) => p.id === id);
      const held = new Held();
      if ((mods & MODS.shift) !== 0) held.edge("ShiftLeft", true);
      const reached = reachedOn(phone, pose);
      return verdict(WEB_DEFAULT_KEYS, held, code, true, false, reached, false, keyboardOn(phone, pose), character);
    });
    for (const [layout, keys] of Object.entries(layouts)) {
      for (const [code, signs] of Object.entries(keys as Record<string, string[]>)) {
        for (const [level, sign] of signs.entries()) {
          if (sign === "Dead") continue;
          const v = open?.(code, level === 1 ? MODS.shift : 0, sign);
          expect(v?.send, `${layout}: ${sign}`).toMatchObject([{ typed: sign }]);
          if (own.has(sign)) expect([v?.prevent, v?.lacks], `${layout}: ${sign}`).toEqual([true, undefined]);
        }
      }
    }
    expect(closed?.("Digit5", 0, "5").send).toEqual([
      { cmd: "key", code: "Digit5", mods: 0, down: true, repeat: false, typed: "5" },
    ]);
  });
});
