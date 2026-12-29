// SPDX-License-Identifier: MPL-2.0
// The key tap's rule in the page: the twin of ngfxe_app_model::tap and ngfxe_app_proto::protocol::verdict, over the
// `KeyBindings` the core sends. What only the page can decide, at once, in its own listener: a window shortcut (the app
// acts on it), and whether to keep the key from the browser (`preventDefault()` for a key the map binds pressed while
// the phone has the keyboard, and for that press's release alone). Everything else — the key map's lookup of the phone
// key, one press however long a key is held — the core does with what this forwards. The generator's cases
// (tap-cases.json) hold this file to the Rust rule edge by edge. Beside the rule, what both cores (the client and the
// mock) do with it: the listeners `attachKeyboard` puts on a page, and the shortcuts a core runs itself.

import type { KeyboardOptions, NgfxeCore } from "./api.ts";
import { KEY_CODES, MODS } from "./generated/protocol.ts";
import type { Face, KeyBindings, KeyVerdict, PhoneCommand, ShortcutName } from "./generated/protocol.ts";

const CODES: ReadonlySet<string> = new Set(KEY_CODES);

/** The Ctrl key of a phone's keyboard, by its name among the phones' keys (`tap::PHONE_CTRL`). */
export const PHONE_CTRL = "kb-ctrl";

/** The modifier bit a key is, or 0 (`tap::modifier_of`). */
export function modifierOf(code: string): number {
  switch (code) {
    case "ShiftLeft":
    case "ShiftRight":
      return MODS.shift;
    case "ControlLeft":
    case "ControlRight":
      return MODS.ctrl;
    case "AltLeft":
    case "AltRight":
      return MODS.alt;
    case "MetaLeft":
    case "MetaRight":
      return MODS.meta;
    default:
      return 0;
  }
}

/** The modifier keys held, each side apart (`tap::Held`): the modifiers are the keys held, so a release counts the
 *  moment it is reported, whatever the OS's own modifier state says by then. And the keys whose press was kept from the
 *  browser for the phone (`keep`), so that their key-up alone is kept too: a key-up the phone holds no press for is the
 *  page's (Space activates a focused button on its key-up). */
export class Held {
  private down: string[] = [];
  private kept: string[] = [];

  /** A key edge: a modifier key's state remembered. */
  edge(code: string, down: boolean): void {
    if (modifierOf(code) === 0) {
      return;
    }
    this.down = this.down.filter((c) => c !== code);
    if (down) {
      this.down.push(code);
    }
  }

  /** The modifiers held now. */
  mods(): number {
    return this.modsBut(() => false);
  }

  /** The modifiers held now, but for the keys that are the phone's own (`tap::Held::mods_but`). */
  modsBut(own: (code: string) => boolean): number {
    return this.down.reduce((m, c) => (own(c) ? m : m | modifierOf(c)), 0);
  }

  /** Whether a Control key held now is the phone's own Ctrl (`tap::Held::phone_ctrl`). */
  phoneCtrl(ctrl: (code: string) => boolean): boolean {
    return this.down.some((c) => modifierOf(c) === MODS.ctrl && ctrl(c));
  }

  /** A key whose press was kept from the browser for the phone (a key the map binds, pressed while the phone had the
   *  keyboard). */
  keep(code: string): void {
    if (!this.kept.includes(code)) {
      this.kept.push(code);
    }
  }

  /** A key's release: whether its press was kept for the phone (`keep`), which is then forgotten. */
  releaseKept(code: string): boolean {
    const was = this.kept.includes(code);
    this.kept = this.kept.filter((c) => c !== code);
    return was;
  }

  /** Forgets them all (the page lost the keyboard: their releases go elsewhere). */
  clear(): void {
    this.down = [];
    this.kept = [];
  }
}

/** The window shortcut a key held with `mods` is (`shortcuts::Table::command`: on macOS a shortcut's Ctrl is the
 *  Command key, and Control+key is the key map's). */
export function shortcutOf(b: KeyBindings, code: string, mods: number): string | null {
  let m = mods;
  if (b.macos) {
    if ((m & MODS.ctrl) !== 0) {
      return null;
    }
    if ((m & MODS.meta) !== 0) {
      m = (m & ~MODS.meta) | MODS.ctrl;
    }
  }
  const s = b.shortcuts.find((x) => x.code === code && x.mods === m);
  return s ? s.command : null;
}

/** Whether a person reaches a key of the phone in its position now, by the key's name. */
export type Reached = (target: string) => boolean;

/** The running phone's: its plugs whatever its position, and the keys the position `pose` says are reached; on a phone
 *  of one position, every key it has. */
export function reachedOn(face: Pick<Face, "names" | "kinds" | "poses">, pose: number | undefined): Reached {
  const at = face.poses[pose ?? 0]?.keys;
  return (target) => {
    const key = face.names.indexOf(target);
    return key >= 0 && (at === undefined || face.kinds[key] === "plug" || at.includes(key));
  };
}

/** The phone key a key held with `mods` presses: its line for exactly these modifiers; with Shift the only one held,
 *  the key's own line. A keyboard's line goes before the others where a person reaches its key
 *  (`KeyMap::lookup_reached`). */
export function targetOf(b: KeyBindings, code: string, mods: number, reached: Reached): string | null {
  const line = (keyboard: boolean) => {
    const find = (m: number) =>
      b.keys.find((k) => (k.keyboard ?? false) === keyboard && k.code === code && k.mods === m);
    return (find(mods) ?? (mods === MODS.shift ? find(0) : undefined))?.target ?? null;
  };
  const typed = line(true);
  return typed !== null && reached(typed) ? typed : line(false);
}

/** Whether a key pressed now is the phone's with the phone's own Ctrl, held with it: no shortcut of the window's then,
 *  whose commands are in its menus. A key the phone lacks is not, so that it stays the window's, never the browser's. */
export function withPhoneCtrl(b: KeyBindings, held: Held, code: string, phone: Reached): boolean {
  return held.phoneCtrl((c) => targetOf(b, c, 0, phone) === PHONE_CTRL) && targetOf(b, code, 0, phone) !== null;
}

const NOTHING: KeyVerdict = { prevent: false, shortcut: null, send: [] };

/** What one key edge does (module head): `held` is updated. `phone`: the running phone, by the keys a person reaches on
 *  it, or null; `textFocus`: a text field has the keyboard. */
export function verdict(
  b: KeyBindings,
  held: Held,
  code: string,
  down: boolean,
  repeat: boolean,
  phone: Reached | null,
  textFocus: boolean,
): KeyVerdict {
  if (!CODES.has(code)) {
    return { ...NOTHING, send: [] };
  }
  held.edge(code, down);
  const phones = phone !== null && !textFocus && withPhoneCtrl(b, held, code, phone);
  if (down && !repeat && !phones) {
    const s = shortcutOf(b, code, held.mods());
    if (s !== null) {
      return { prevent: true, shortcut: s, send: [] };
    }
  }
  if (phone === null) {
    if (!down) {
      held.releaseKept(code);
    }
    return { ...NOTHING, send: [] };
  }
  // a modifier key the map gives to the phone (a keyboard's Shift, Ctrl and Chr) is held there as any key is: it changes
  // no other key's line, and its key-up lets go of itself alone
  const own = (c: string) => targetOf(b, c, 0, phone) !== null;
  const mods = held.modsBut(own);
  const send: PhoneCommand[] = [];
  if (!(down && textFocus)) {
    send.push({ cmd: "key", code, mods, down, repeat });
  }
  if (!down && (modifierOf(code) & (MODS.ctrl | MODS.meta)) !== 0 && !own(code)) {
    // Chromium drops a letter's key-up under either, and so may an OS shortcut: every held key lets go
    send.push({ cmd: "focus_lost" });
  }
  const bound = !textFocus && targetOf(b, code, mods, phone) !== null;
  // a key-down the map binds, pressed while the phone has the keyboard, is kept from the browser and remembered; a
  // key-up only when its press was (`Held.keep`): Space's key-up activates a focused button
  let prevent = bound;
  if (down) {
    if (bound) {
      held.keep(code);
    }
  } else {
    prevent = held.releaseKept(code);
  }
  return { prevent, shortcut: null, send };
}

/** The platform is macOS, as the page's navigator says (a shortcut's Ctrl is the Command key there). */
export function onMac(): boolean {
  const nav = (globalThis as { navigator?: { platform?: string; userAgent?: string } }).navigator;
  return /^mac/i.test(nav?.platform ?? "") || (nav?.userAgent ?? "").includes("Macintosh");
}

/** The shortcuts a core can run itself, as a window's menu runs them (`runShortcut`). */
export function runShortcut(core: NgfxeCore, name: ShortcutName): boolean {
  switch (name) {
    case "power":
      core.command({ cmd: "power" });
      return true;
    case "pause":
      core.command({ cmd: core.status?.paused ? "resume" : "pause" });
      return true;
    case "speed":
      core.command({ cmd: "full_speed", on: !(core.status?.fast ?? false) });
      return true;
    case "hangup":
      core.command({ cmd: "hangup", from: "" });
      return true;
    case "save":
      core.command({ cmd: "save_snapshot" });
      return true;
    case "load-last":
      core.command({ cmd: "load_snapshot", path: null });
      return true;
    case "screenshot":
      core.command({ cmd: "screenshot", scale: 1 });
      return true;
    case "keymap-reload": {
      const text = core.keymapText();
      if (text !== null) {
        void core.writeKeymap(text);
      }
      return true;
    }
    default:
      return false;
  }
}

/** `attachKeyboard`'s listeners (the tap's placement part, `ngfxe_app_model::tap`): key edges
 *  on `target` in the capture phase; a blur, the page hidden: every held key lets go (and, hidden, the kept state
 *  written). Not at `pagehide`: a page that may be kept for Back must ask its core for nothing then — Chrome crashes the
 *  tab when a kept page's worker writes a file another page then asks for (the web app's `app/leave.ts`) — and a page
 *  that goes ends its core (`dispose`). */
export function attachKeys(core: NgfxeCore, target: EventTarget, options: KeyboardOptions): () => void {
  const persist = options.persistOnHide ?? true;
  const key = (down: boolean) => (ev: Event) => {
    const k = ev as KeyboardEvent;
    const v = core.keyboard({
      code: k.code,
      down,
      repeat: k.repeat,
      textFocus: options.textFocus?.() ?? false,
    });
    if (v.prevent) {
      k.preventDefault();
    }
  };
  const onDown = key(true);
  const onUp = key(false);
  const onBlur = () => core.focusLost();
  const doc = (globalThis as { document?: Document }).document;
  // the page's window (Node, a test, has none: only the target's keys then)
  const win =
    typeof (globalThis as { addEventListener?: unknown }).addEventListener === "function"
      ? (globalThis as unknown as EventTarget)
      : null;
  const onVisibility = () => {
    if (doc?.hidden) {
      core.focusLost();
      if (persist && core.face) {
        core.command({ cmd: "persist" });
      }
    }
  };
  target.addEventListener("keydown", onDown, { capture: true });
  target.addEventListener("keyup", onUp, { capture: true });
  win?.addEventListener("blur", onBlur);
  doc?.addEventListener("visibilitychange", onVisibility);
  return () => {
    target.removeEventListener("keydown", onDown, { capture: true });
    target.removeEventListener("keyup", onUp, { capture: true });
    win?.removeEventListener("blur", onBlur);
    doc?.removeEventListener("visibilitychange", onVisibility);
  };
}
