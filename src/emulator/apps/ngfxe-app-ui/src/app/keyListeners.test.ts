// SPDX-License-Identifier: MPL-2.0
// The page's key listeners: codes to the core, `preventDefault()` for bound keys and shortcuts, window commands,
// nothing to the phone while a text field has the keyboard (its key-up still goes), and every held key let go on blur
// and when hidden.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { running, runningStore, started, type Harness } from "../test/harness";
import { HINT_APART_MS } from "../model/input/keyHints";
import { installKeys } from "./keyListeners";

let h: Harness;
let uninstall: () => void;

beforeEach(async () => {
  h = await started();
  await h.store.getState().powerOn();
  await running(h);
  uninstall = installKeys(h.store, h.core, window);
});

afterEach(() => {
  uninstall();
  h.store.getState().closePhone();
  h.core.dispose();
  document.body.innerHTML = "";
});

function key(target: EventTarget, code: string, down: boolean, init: KeyboardEventInit = {}): KeyboardEvent {
  const e = new KeyboardEvent(down ? "keydown" : "keyup", { code, bubbles: true, cancelable: true, ...init });
  // happy-dom takes either Alt for AltGr
  vi.spyOn(e, "getModifierState").mockImplementation((m) => m === "AltGraph" && init.modifierAltGraph === true);
  target.dispatchEvent(e);
  return e;
}

describe("the page's keys", () => {
  it("forward NumpadMultiply to the phone's * and keep it from the browser", () => {
    const kb = vi.spyOn(h.core, "keyboard");
    const down = key(document.body, "NumpadMultiply", true);
    expect(kb).toHaveBeenLastCalledWith({ code: "NumpadMultiply", down: true, repeat: false, textFocus: false });
    expect(down.defaultPrevented).toBe(true);
    const star = h.store.getState().phone?.face.names.indexOf("*") ?? -1;
    expect(h.store.getState().phone?.status.keys_down).toEqual([star]);
    const up = key(document.body, "NumpadMultiply", false);
    expect(up.defaultPrevented).toBe(true);
    expect(h.store.getState().keyLog.at(-2)).toMatchObject({ code: "NumpadMultiply", route: "phone", action: "phone" });
  });

  it("open the command palette with Ctrl K or ⌘K, never pressing the phone's K and kept from the browser", () => {
    const kb = vi.spyOn(h.core, "keyboard");
    const ctrl = key(document.body, "KeyK", true, { ctrlKey: true });
    expect(ctrl.defaultPrevented).toBe(true);
    expect(kb).not.toHaveBeenCalledWith(expect.objectContaining({ code: "KeyK", down: true }));
    expect(h.store.getState().palette).toBe(true);
    expect(h.store.getState().keyLog.at(-1)).toMatchObject({ code: "KeyK", action: "palette" });
    key(document.body, "KeyK", false);
    key(document.body, "KeyK", true, { metaKey: true });
    expect(h.store.getState().palette).toBe(false);
    key(document.body, "KeyK", false);
    // with a dialog open the key is the dialog's
    h.store.getState().openDialog("about");
    key(document.body, "KeyK", true, { ctrlKey: true });
    expect(h.store.getState().palette).toBe(false);
    expect(h.store.getState().keyLog.at(-1)?.action).not.toBe("palette");
    key(document.body, "KeyK", false);
    h.store.getState().closeDialog();
  });

  it("leave an unbound key to the browser, but for the reload and the caret browsing beside the phone's keys", () => {
    const kept = (code: string, init: KeyboardEventInit = {}) => {
      const down = key(document.body, code, true, init);
      key(document.body, code, false, init);
      return down.defaultPrevented;
    };
    expect(["F9", "F5", "F7"].map((code) => kept(code))).toEqual([false, true, true]);
    expect(kept("Slash", { key: "/" })).toBe(true);
    expect(h.store.getState().phone?.status.keys_down).toEqual([]);
  });

  it("carry the OS's repeat flag (the core drops the repeat)", () => {
    const kb = vi.spyOn(h.core, "keyboard");
    key(document.body, "Digit5", true);
    key(document.body, "Digit5", true, { repeat: true });
    expect(kb).toHaveBeenLastCalledWith({ code: "Digit5", down: true, repeat: true, textFocus: false });
    key(document.body, "Digit5", false);
  });

  it("run the web's shortcuts: Alt+Shift+P pauses, Ctrl+Space too", () => {
    key(document.body, "AltLeft", true);
    key(document.body, "ShiftLeft", true);
    const p = key(document.body, "KeyP", true);
    expect(p.defaultPrevented).toBe(true);
    expect(h.store.getState().phone?.status.paused).toBe(true);
    expect(h.store.getState().keyLog.at(-1)).toMatchObject({ code: "KeyP", action: "shortcut pause" });
    key(document.body, "KeyP", false);
    key(document.body, "ShiftLeft", false);
    key(document.body, "AltLeft", false);
    key(document.body, "ControlLeft", true);
    key(document.body, "Space", true);
    expect(h.store.getState().phone?.status.paused).toBe(false);
    key(document.body, "Space", false);
    key(document.body, "ControlLeft", false);
  });

  it("give a text field its typing, and still let a key go", () => {
    const input = document.createElement("input");
    document.body.append(input);
    input.focus();
    const kb = vi.spyOn(h.core, "keyboard");
    const down = key(input, "Digit5", true);
    expect(down.defaultPrevented).toBe(false);
    expect(kb).not.toHaveBeenCalled();
    key(input, "Digit5", false);
    expect(kb).toHaveBeenCalledWith({ code: "Digit5", down: false, repeat: false, textFocus: false });
  });

  it("ask only the shortcuts while a button has the keyboard", () => {
    const b = document.createElement("button");
    document.body.append(b);
    b.focus();
    const kb = vi.spyOn(h.core, "keyboard");
    const enter = key(b, "Enter", true);
    expect(kb).toHaveBeenLastCalledWith({ code: "Enter", down: true, repeat: false, textFocus: true });
    expect(enter.defaultPrevented).toBe(false);
    key(b, "Enter", false);
  });

  it("leave a bound key to a focused button, its press and its release (the phone holds no press for it)", () => {
    const b = document.createElement("button");
    document.body.append(b);
    b.focus();
    expect(key(b, "Digit5", true).defaultPrevented).toBe(false);
    expect(key(b, "Digit5", false).defaultPrevented).toBe(false);
    expect(h.store.getState().phone?.status.keys_down).toEqual([]);
  });

  it("leave Space to the page on a phone without select (the six's keys): a focused button's press and release", () => {
    expect(h.store.getState().phone?.face.names).not.toContain("select");
    const b = document.createElement("button");
    document.body.append(b);
    b.focus();
    expect(key(b, "Space", true).defaultPrevented).toBe(false);
    // the button acts on Space's key-up: the phone holds no press for it, so it is the button's
    expect(key(b, "Space", false).defaultPrevented).toBe(false);
    b.blur();
    expect(key(document.body, "Space", true).defaultPrevented).toBe(false);
    expect(key(document.body, "Space", false).defaultPrevented).toBe(false);
    expect(h.store.getState().phone?.status.keys_down).toEqual([]);
  });

  it("press select with Space on a phone that has it (the 3220's keys), and leave a focused button its Space", async () => {
    uninstall();
    const s = await started({ tickMs: 20, keys: ["select"] });
    await s.store.getState().powerOn();
    await running(s);
    uninstall = installKeys(s.store, s.core, window);
    try {
      const select = s.store.getState().phone?.face.names.indexOf("select") ?? -1;
      expect(select).toBeGreaterThanOrEqual(0);
      const down = key(document.body, "Space", true);
      expect(down.defaultPrevented).toBe(true);
      expect(s.store.getState().phone?.status.keys_down).toEqual([select]);
      expect(key(document.body, "Space", false).defaultPrevented).toBe(true);
      expect(s.store.getState().keyLog.at(-2)).toMatchObject({ code: "Space", route: "phone", action: "phone" });
      // a focused button keeps its Space, its press and its release
      const b = document.createElement("button");
      document.body.append(b);
      b.focus();
      expect(key(b, "Space", true).defaultPrevented).toBe(false);
      expect(key(b, "Space", false).defaultPrevented).toBe(false);
    } finally {
      s.store.getState().closePhone();
      s.core.dispose();
    }
  });

  it("press the Menu and C keys on a phone that has them, never while a text field or a button has the keyboard, and Edit with Alt", async () => {
    uninstall();
    const s = await started({ tickMs: 20, keys: ["menu", "edit", "clear"] });
    await s.store.getState().powerOn();
    await running(s);
    uninstall = installKeys(s.store, s.core, window);
    const phone = () => s.store.getState().phone;
    const downs = () => phone()?.status.keys_down.map((k) => phone()?.face.names[k]);
    try {
      const field = document.createElement("input");
      const button = document.createElement("button");
      document.body.append(field, button);
      for (const [code, name] of [
        ["F10", "menu"],
        ["ContextMenu", "menu"],
        ["Delete", "clear"],
      ] as const) {
        (document.activeElement as HTMLElement | null)?.blur();
        expect(key(document.body, code, true).defaultPrevented, code).toBe(true);
        expect(downs()).toEqual([name]);
        key(document.body, code, false);
        expect(downs()).toEqual([]);
        for (const at of [field, button]) {
          at.focus();
          expect(key(at, code, true).defaultPrevented, code).toBe(false);
          expect(downs()).toEqual([]);
          key(at, code, false);
        }
      }
      (document.activeElement as HTMLElement | null)?.blur();
      key(document.body, "AltLeft", true);
      expect(key(document.body, "KeyE", true).defaultPrevented).toBe(true);
      expect(downs()).toEqual(["edit"]);
      key(document.body, "KeyE", false);
      key(document.body, "AltLeft", false);
    } finally {
      s.store.getState().closePhone();
      s.core.dispose();
    }
  });

  describe("on a phone with a keyboard", () => {
    let c: Harness;
    const downs = () => {
      const p = c.store.getState().phone;
      return p?.status.keys_down.map((k) => p.face.names[k]);
    };
    const on = (platform: string) => vi.spyOn(window.navigator, "platform", "get").mockReturnValue(platform);
    const keys = () => {
      uninstall();
      uninstall = installKeys(c.store, c.core, window);
    };

    beforeEach(async () => {
      c = await runningStore("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
      c.core.command({ cmd: "pose", pose: 1 });
      c.store.setState({ notice: null });
      keys();
    });

    afterEach(() => {
      vi.restoreAllMocks();
      c.store.getState().closePhone();
      c.core.dispose();
    });

    it("type with the computer's while it is open, and press the cover's keys once it is closed", () => {
      expect(key(document.body, "KeyA", true).defaultPrevented).toBe(true);
      expect(downs()).toEqual(["kb-a"]);
      key(document.body, "KeyA", false);
      expect(key(document.body, "Tab", true).defaultPrevented).toBe(true);
      key(document.body, "Tab", false);
      key(document.body, "Digit5", true);
      expect(downs()).toEqual(["kb-5"]);
      // closed under the finger: the key it holds comes up with it
      c.core.command({ cmd: "pose", pose: 0 });
      key(document.body, "Digit5", false);
      expect(downs()).toEqual([]);
      key(document.body, "Digit5", true);
      expect(downs()).toEqual(["5"]);
      key(document.body, "Digit5", false);
      expect(key(document.body, "Tab", true).defaultPrevented).toBe(false);
      key(document.body, "Tab", false);
    });

    it("hold its Shift, Ctrl and Chr with other keys, each up by itself", () => {
      for (const [code, name] of [
        ["ShiftLeft", "kb-lshift"],
        ["ControlRight", "kb-ctrl"],
        ["AltRight", "kb-func"],
      ] as const) {
        key(document.body, code, true);
        key(document.body, "KeyC", true);
        expect(downs(), code).toEqual(expect.arrayContaining([name, "kb-c"]));
        key(document.body, code, false);
        expect(downs(), code).toEqual(["kb-c"]);
        key(document.body, "KeyC", false);
      }
      // the left Alt is the window's: with it the digits are the program keys
      key(document.body, "AltLeft", true);
      key(document.body, "Digit1", true);
      expect(downs()).toEqual(["kb-desk"]);
      key(document.body, "Digit1", false);
      key(document.body, "AltLeft", false);
    });

    it("take Ctrl with a key while it is open, and leave it to the window closed", () => {
      const action = () => c.store.getState().keyLog.at(-1)?.action;
      const paused = () => c.store.getState().phone?.status.paused;
      key(document.body, "ControlLeft", true);
      expect(key(document.body, "Space", true).defaultPrevented).toBe(true);
      expect([action(), paused(), downs()?.sort()]).toEqual(["phone", false, ["kb-ctrl", "kb-space"]]);
      key(document.body, "Space", false);
      // a key it lacks is the window's still, and not the browser's
      expect(key(document.body, "Minus", true).defaultPrevented).toBe(true);
      expect(action()).toBe("shortcut zoom-out");
      key(document.body, "Minus", false);
      // the page's commands open from there, and the phone's keys are let go
      expect(key(document.body, "KeyK", true, { ctrlKey: true }).defaultPrevented).toBe(true);
      expect([c.store.getState().palette, downs()]).toEqual([true, []]);
      key(document.body, "KeyK", false);
      c.store.getState().setPalette(false);
      key(document.body, "ControlLeft", false);
      expect(downs()).toEqual([]);
      c.core.command({ cmd: "pose", pose: 0 });
      key(document.body, "ControlLeft", true);
      expect(key(document.body, "Space", true).defaultPrevented).toBe(true);
      expect([action(), paused(), downs()]).toEqual(["shortcut pause", true, []]);
      key(document.body, "Space", false);
      key(document.body, "ControlLeft", false);
    });

    it("take Chr and Shift with a key; the other Alt and Shift, which change the layout, do nothing", () => {
      const action = () => c.store.getState().keyLog.at(-1)?.action;
      for (const [alt, does, pressed] of [
        ["AltRight", "phone", ["kb-func", "kb-lshift", "kb-p"]],
        ["AltLeft", "phone", []],
      ] as const) {
        key(document.body, alt, true);
        key(document.body, "ShiftLeft", true);
        expect(key(document.body, "KeyP", true).defaultPrevented).toBe(true);
        expect([action(), downs()?.sort()], alt).toEqual([does, pressed]);
        for (const code of ["KeyP", "ShiftLeft", alt]) key(document.body, code, false);
      }
    });

    it("let go of a modifier that made an accent in a text field, and leave the field its keys", () => {
      const input = document.createElement("input");
      document.body.append(input);
      input.focus();
      const kb = vi.spyOn(c.core, "keyboard");
      key(input, "AltLeft", true);
      expect(key(input, "KeyE", true, { isComposing: true }).defaultPrevented).toBe(false);
      expect(kb).not.toHaveBeenCalledWith(expect.objectContaining({ code: "KeyE", down: true }));
      for (const code of ["KeyE", "AltLeft"]) key(input, code, false, { isComposing: true });
      input.remove();
      // the next letter is the phone's, with no Alt
      key(document.body, "KeyC", true, { key: "c" });
      expect(downs()).toEqual(["kb-c"]);
      key(document.body, "KeyC", false);
    });

    it("let go of the Ctrl that Windows presses with AltGr", () => {
      on("Win32");
      keys();
      const altGr = (down: boolean) => {
        key(document.body, "ControlLeft", down);
        key(document.body, "AltRight", down, { key: "AltGraph" });
      };
      altGr(true);
      expect(downs()).toEqual(["kb-func"]);
      altGr(false);
      expect(downs()).toEqual([]);
    });

    it("give the phone the character a key types, but for a key held with an Alt that makes none", () => {
      const typed = (platform: string, code: string, init: KeyboardEventInit) => {
        on(platform);
        keys();
        const kb = vi.spyOn(c.core, "keyboard");
        key(document.body, code, true, init);
        const press = kb.mock.calls.at(-1)?.[0].typed;
        key(document.body, code, false, init);
        expect(kb.mock.calls.at(-1)?.[0].typed).toBeUndefined();
        kb.mockRestore();
        return press;
      };
      const altGr = { modifierAltGraph: true, altKey: true, ctrlKey: true };
      expect(typed("Win32", "KeyZ", { key: "y" })).toBe("y");
      expect(typed("Win32", "Space", { key: " " })).toBe(" ");
      expect(typed("Win32", "KeyQ", { key: "@", ...altGr })).toBe("@");
      expect(typed("Win32", "Enter", { key: "Enter" })).toBeUndefined();
      expect(typed("Win32", "Digit1", { key: "1", altKey: true })).toBeUndefined();
      expect(typed("Win32", "Equal", { key: "Dead" })).toBe("\u0301");
      expect(typed("MacIntel", "KeyL", { key: "@", altKey: true })).toBe("@");
    });

    it("take the number block without NumLock for the keys named on it, a release as its press", () => {
      const kb = vi.spyOn(c.core, "keyboard");
      const code = () => kb.mock.lastCall?.[0].code;
      key(document.body, "Numpad7", true, { key: "Home" });
      expect(code()).toBe("Home");
      key(document.body, "Numpad7", false, { key: "7" });
      expect(code()).toBe("Home");
      key(document.body, "Numpad7", true, { key: "7" });
      expect(code()).toBe("Numpad7");
      key(document.body, "Numpad7", false, { key: "7" });
      // closed it is a phone with number keys: its figures
      c.core.command({ cmd: "pose", pose: 0 });
      key(document.body, "Numpad4", true, { key: "ArrowLeft" });
      expect([code(), downs()]).toEqual(["Numpad4", ["4"]]);
      key(document.body, "Numpad4", false, { key: "ArrowLeft" });
    });

    it("keep the browser's menu closed for a Menu key that the phone took", () => {
      const menu = () => {
        const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
        document.body.dispatchEvent(e);
        return e.defaultPrevented;
      };
      expect(menu()).toBe(false);
      key(document.body, "ContextMenu", true);
      expect(downs()).toEqual(["kb-menu"]);
      key(document.body, "ContextMenu", false);
      expect(menu()).toBe(true);
      document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
      expect(menu()).toBe(false);
      key(document.body, "ContextMenu", true);
      key(document.body, "ContextMenu", false);
      key(document.body, "KeyA", true);
      key(document.body, "KeyA", false);
      expect(menu()).toBe(false);
    });

    it("say that the phone lacks a sign, not at every key in a row, and once that its letters are Latin", () => {
      vi.useFakeTimers({ toFake: ["Date"] });
      const show = vi.spyOn(c.store.getState(), "showNotice");
      const press = (lacks?: string, instead?: string) => {
        show.mockClear();
        vi.spyOn(c.core, "keyboard").mockReturnValueOnce({ prevent: true, shortcut: null, lacks, instead });
        key(document.body, "KeyQ", true);
        return show.mock.lastCall?.[0].text;
      };
      const sign = "Not on this phone's keyboard. Its own table of signs: right Alt";
      try {
        expect(press()).toBeUndefined();
        expect(press("й", "q")).toBe("This phone's keyboard has Latin letters only");
        expect(press("ц", "w")).toBeUndefined();
        expect(press("№")).toBe(sign);
        expect(press("\u0301")).toBeUndefined();
        vi.setSystemTime(Date.now() + HINT_APART_MS);
        expect(press("\u0301")).toBe(sign);
        // no key of the computer's opens the table
        c.store.setState({ keymap: null });
        vi.setSystemTime(Date.now() + HINT_APART_MS);
        expect(press("№")).toBe("Not on this phone's keyboard");
      } finally {
        vi.useRealTimers();
      }
    });
  });

  it("say where a phone without letter keys is written on, once, and that a sign isn't on its keys", () => {
    const show = vi.spyOn(h.store.getState(), "showNotice");
    const press = (code: string, init: KeyboardEventInit) => {
      key(document.body, code, true, init);
      key(document.body, code, false, init);
      return show.mock.lastCall?.[0].text;
    };
    expect(press("Digit5", { key: "5" })).toBeUndefined();
    expect(press("KeyF", { key: "f" })).toBe("This phone has no letter keys: write with its number keys");
    expect(press("Slash", { key: "/" })).toBe("Not on this phone's keys");
    press("KeyG", { key: "g" });
    press("Comma", { key: "," });
    expect(show).toHaveBeenCalledTimes(2);
    show.mockClear();
    const { phone } = h.store.getState();
    if (!phone) throw new Error("no phone");
    const displays = phone.face.displays.map((d) => ({ ...d, touch: true }));
    h.store.setState({ phone: { ...phone, face: { ...phone.face, names: ["up", "select", "power"], displays } } });
    expect(press("Enter", { key: "Enter" })).toBeUndefined();
    vi.spyOn(h.core, "keyboard").mockReturnValue({ prevent: true, shortcut: null, lacks: "p" });
    expect(press("KeyP", { key: "p" })).toBe("This phone has no letter keys: write on its display");
    press("KeyA", { key: "a" });
    expect(show).toHaveBeenCalledTimes(1);
  });

  it("let every held key go on blur, and write the kept state when hidden — never at pagehide", () => {
    const lost = vi.spyOn(h.core, "focusLost");
    const cmd = vi.spyOn(h.core, "command");
    key(document.body, "Digit5", true);
    window.dispatchEvent(new Event("blur"));
    expect(lost).toHaveBeenCalledTimes(1);
    expect(h.store.getState().phone?.status.keys_down).toEqual([]);
    Object.defineProperty(document, "hidden", { value: true, configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
    expect(lost).toHaveBeenCalledTimes(2);
    expect(cmd).toHaveBeenCalledWith({ cmd: "persist" });
    Object.defineProperty(document, "hidden", { value: false, configurable: true });
    // left, the page ends its core and asks nothing of it (./leave.ts)
    const asked = cmd.mock.calls.length;
    window.dispatchEvent(new Event("pagehide"));
    expect(cmd).toHaveBeenCalledTimes(asked);
  });

  it("do nothing without a phone", () => {
    h.store.getState().closePhone();
    const kb = vi.spyOn(h.core, "keyboard");
    const e = key(document.body, "Digit5", true);
    expect(kb).not.toHaveBeenCalled();
    expect(e.defaultPrevented).toBe(false);
  });
});

describe("a phone's lid", () => {
  /** The communicator, its keys on the page's window, as it stands in `pose`. */
  async function lid(pose: "open" | "closed"): Promise<Harness> {
    uninstall();
    const c = await runningStore("phone:communicator", { mock: { tickMs: 20, skins: "communicator" } });
    uninstall = installKeys(c.store, c.core, window);
    const at = c.store.getState().phone?.face.poses.findIndex((p) => p.id === pose) ?? -1;
    c.store.getState().setPose(at);
    await vi.waitFor(() => {
      expect(c.store.getState().phone?.status.pose).toBe(at);
    });
    return c;
  }
  const at = (c: Harness) => c.store.getState().phone?.face.poses[c.store.getState().phone?.status.pose ?? -1]?.id;
  const tap = (code: string, init: KeyboardEventInit = {}) => {
    const e = key(document.body, code, true, init);
    key(document.body, code, false, init);
    return e;
  };

  it("closed, keeps letters from the keys on its cover and says where they are typed; digits press them", async () => {
    const c = await lid("closed");
    const downs = () => c.store.getState().phone?.status.keys_down.length;
    key(document.body, "KeyQ", true, { key: "q" });
    expect(downs()).toBe(0);
    key(document.body, "KeyQ", false);
    expect(c.store.getState().notice).toMatchObject({ text: "Open the lid to type (F8)", error: false });
    key(document.body, "Digit5", true, { key: "5" });
    expect(downs()).toBe(1);
    key(document.body, "Digit5", false);
    c.core.dispose();
  });

  it("is opened and closed by F8, once however long it is held", async () => {
    const c = await lid("closed");
    const down = key(document.body, "F8", true);
    key(document.body, "F8", true, { repeat: true });
    key(document.body, "F8", false);
    expect(down.defaultPrevented).toBe(true);
    await vi.waitFor(() => {
      expect(at(c)).toBe("open");
    });
    tap("F8");
    await vi.waitFor(() => {
      expect(at(c)).toBe("closed");
    });
    c.core.dispose();
  });

  it("leaves F8 to the browser on a phone of one position, and letters to its keys", () => {
    const press = vi.spyOn(h.core, "keyboard");
    expect(tap("F8").defaultPrevented).toBe(false);
    tap("KeyQ", { key: "q" });
    expect(press).toHaveBeenCalledWith(expect.objectContaining({ code: "KeyQ", down: true, textFocus: false }));
  });
});
