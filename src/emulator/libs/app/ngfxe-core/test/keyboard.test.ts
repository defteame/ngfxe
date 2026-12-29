// SPDX-License-Identifier: MPL-2.0
// `attachKeyboard`: the key rule wired to a target's key events — the phone's keys kept from the browser, a shortcut
// announced, a repeat no second press, the listeners gone when detached.

import { afterEach, describe, expect, it } from "vitest";

import { MOCK_FACE, MOCK_KEYS, MockCore } from "../src/mock/index.ts";

const cores: MockCore[] = [];
afterEach(() => cores.splice(0).forEach((c) => c.dispose()));

/** A key event as a browser makes one, cancelable: its `code` and `repeat`, and what it types. */
function key(type: "keydown" | "keyup", code: string, repeat = false, typed = "Unidentified"): Event {
  const e = { code, repeat, key: typed, altKey: false, getModifierState: () => false };
  return Object.assign(new Event(type, { cancelable: true }), e);
}

describe("attachKeyboard", () => {
  it("presses the phone's keys, keeps them from the browser and lets go when detached", async () => {
    const c = new MockCore({ macos: false });
    cores.push(c);
    const m = await c.library();
    await c.open(MOCK_KEYS.phone, m.defaults);
    const target = new EventTarget();
    const shortcuts: string[] = [];
    c.on("shortcut", (s) => shortcuts.push(s.name));
    const detach = c.attachKeyboard(target, { textFocus: () => false });
    const star = MOCK_FACE.names.indexOf("*");
    const down = key("keydown", "NumpadMultiply");
    target.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    expect(c.status?.keys_down).toEqual([star]);
    target.dispatchEvent(key("keydown", "NumpadMultiply", true));
    target.dispatchEvent(key("keyup", "NumpadMultiply"));
    expect(c.status?.keys_down).toEqual([]);
    // a key the map leaves alone goes to the browser
    const f12 = key("keydown", "F12");
    target.dispatchEvent(f12);
    expect(f12.defaultPrevented).toBe(false);
    // the web's pause
    target.dispatchEvent(key("keydown", "AltLeft"));
    target.dispatchEvent(key("keydown", "ShiftLeft"));
    const p = key("keydown", "KeyP");
    target.dispatchEvent(p);
    expect(p.defaultPrevented).toBe(true);
    expect(shortcuts).toEqual(["pause"]);
    detach();
    target.dispatchEvent(key("keydown", "NumpadMultiply"));
    expect(c.status?.keys_down).toEqual([]);
  });
});
