// SPDX-License-Identifier: MPL-2.0
// The key tap's rule in the page: the twin of ngfxe_app_model::tap and ngfxe_app_proto::protocol::verdict, over the
// `KeyBindings` the core sends. What only the page can decide, at once, in its own listener: a window shortcut (the app
// acts on it), and whether to keep the key from the browser (`preventDefault()` for a key the map binds or that types a
// character, pressed while the phone has the keyboard, and for that press's release alone). Everything else — the key
// map's lookup of the phone key, one press however long a key is held — the core does with what this forwards. The
// generator's cases (tap-cases.json) hold this file to the Rust rule edge by edge. A key that types a character goes by
// the character, on a phone's keyboard (./typing.ts) and on number keys. Beside the rule, what both cores (the client and
// the mock) do with it: the listeners `attachKeyboard` puts on a page, and the shortcuts a core runs itself.

import type { KeyboardOptions, NgfxeCore } from "./api.ts";
import { KEY_CODES, MODS } from "./generated/protocol.ts";
import type { Face, KeyBindings, KeyChord, KeyVerdict, PhoneCommand, ShortcutName } from "./generated/protocol.ts";
import {
  NumberBlock,
  aimOf,
  bringsCtrl,
  characterOf,
  keyboardOn,
  strokeOfSign,
  typesSign,
  withCommand,
} from "./typing.ts";
import type { Keyboard } from "./typing.ts";

const CODES: ReadonlySet<string> = new Set(KEY_CODES);

/** The letters and the figures above them, by their place. */
const LETTER_OR_FIGURE = /^(Key[A-Z]|Digit[0-9])$/;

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

/** What the keys held on a Mac are in a key map's line (`Mods::on_mac`): Control with Option is Alt, since Option alone
 *  makes the layout's signs, and Option alone is Option. */
function onMacMods(mods: number): number {
  if ((mods & MODS.alt) === 0) return mods;
  return (mods & MODS.ctrl) === 0 ? (mods & ~MODS.alt) | MODS.option : mods & ~MODS.ctrl;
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

  /** The modifier keys held but `code`, each with whether it is the phone's own (`owns`). */
  owned(code: string, bound: (code: string) => boolean, mac: boolean): [string, boolean][] {
    return this.down.filter((c) => c !== code).map((c) => [c, this.owns(c, bound, mac)]);
  }

  /** Whether a modifier key is the phone's own now: one that the key map gives to it (`bound`), but no Control key held
   *  on a Mac with an Option key that is none of the phone's (`tap::Held::owns`). */
  owns(code: string, bound: (code: string) => boolean, mac = false): boolean {
    const windowAlt = (c: string) => modifierOf(c) === MODS.alt && !bound(c);
    return bound(code) && !(mac && modifierOf(code) === MODS.ctrl && this.holds(windowAlt));
  }

  /** The modifiers held now, but for the keys that are the phone's own, as a key map's lines name them
   *  (`tap::Held::mods_but`). */
  modsBut(bound: (code: string) => boolean, mac = false): number {
    const mods = this.down.reduce((m, c) => (this.owns(c, bound, mac) ? m : m | modifierOf(c)), 0);
    return mac ? onMacMods(mods) : mods;
  }

  /** The modifiers whose line a key is looked up by: `modsBut`'s, and Shift too for a letter or a figure held with Alt,
   *  though Shift is the phone's own (`tap::Held::mods_for`): the two change the computer's layout. */
  modsFor(code: string, bound: (code: string) => boolean, mac = false): number {
    const mods = this.modsBut(bound, mac);
    const both = (mods & MODS.alt) !== 0 && (this.mods() & MODS.shift) !== 0;
    return both && LETTER_OR_FIGURE.test(code) ? mods | MODS.shift : mods;
  }

  /** Whether a modifier key held now is one that `is` says (`tap::Held::holds`). */
  holds(is: (code: string) => boolean): boolean {
    return this.down.some(is);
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
 *  of one position, every key it has. What it does with several keys is reached where each of them is. */
export function reachedOn(
  face: Pick<Face, "names" | "kinds" | "poses" | "strokes">,
  pose: number | undefined,
): Reached {
  const at = face.poses[pose ?? 0]?.keys;
  const reached = (key: number) => key >= 0 && (at === undefined || face.kinds[key] === "plug" || at.includes(key));
  return (target) => {
    const stroke = face.strokes?.find((s) => s.name === target);
    return stroke === undefined
      ? reached(face.names.indexOf(target))
      : [...(stroke.held ?? []), stroke.key].every(reached);
  };
}

/** The phone key a key held with `mods` presses: its line for exactly these modifiers; with Shift the only one held,
 *  the key's own line. A keyboard's line goes before the others where a person reaches its key
 *  (`KeyMap::lookup_reached`). */
export function targetOf(b: KeyBindings, code: string, mods: number, reached: Reached): string | null {
  return lineOf(b, code, mods, reached)?.target ?? null;
}

/** The line of `targetOf`. */
function lineOf(b: KeyBindings, code: string, mods: number, reached: Reached): KeyChord | undefined {
  const line = (keyboard: boolean) => {
    const find = (m: number) =>
      b.keys.find((k) => (k.keyboard ?? false) === keyboard && k.code === code && k.mods === m);
    // with Shift a key without a line of its own, and an arrow with Alt, is the key alone (`takes_its_own_line`)
    const own = mods === MODS.shift || (mods === MODS.alt && code.startsWith("Arrow"));
    return find(mods) ?? (own ? find(0) : undefined);
  };
  const typed = line(true);
  return typed !== undefined && reached(typed.target) ? typed : line(false);
}

/** Whether a key pressed now is the phone's by the phone's own Ctrl or Chr, held with it (`Typing::claims`): no shortcut
 *  of the window's then, whose commands are in its menus. A key the phone lacks is not, so that it stays the window's,
 *  never the browser's. Nor is a letter or a figure with Alt and Shift a shortcut on such a keyboard: the two change the
 *  computer's layout, and what is typed right after them is meant for the phone. `keyboard`: the phone's, while a person reaches
 *  it; `types`: the key types a character that presses something on it. */
function claimedByPhone(
  b: KeyBindings,
  held: Held,
  code: string,
  phone: Reached,
  keyboard: Keyboard | null,
  types = false,
): boolean {
  if (keyboard === null) return false;
  if (held.mods() === (MODS.alt | MODS.shift) && LETTER_OR_FIGURE.test(code)) return true;
  const { typing, names } = keyboard;
  const claims = [typing.ctrl, typing.third].flatMap((k) => (k === undefined ? [] : (names[k] ?? [])));
  const claimed = held.holds((c) => claims.includes(targetOf(b, c, 0, phone) ?? ""));
  return claimed && (types || targetOf(b, code, 0, phone) !== null);
}

/** What a press types on the phone. */
interface Typed {
  sign: string;
  /** Whether it presses something. */
  presses: boolean;
  /** The letter typed in its stead. */
  instead: string | undefined;
  /** Whether it is held with a Mac's Command key, which is the phone's Ctrl then. */
  command: boolean;
}

/** What a press that types `sign` does on the phone, held with `mods`, the modifiers that aren't the phone's; null where
 *  it counts by its place: one with a line that a person wrote, one with a modifier of the window's. The Alt with which a
 *  layout makes a sign (and the Ctrl that Windows presses with it; a Mac's Option) is none, where the phone has the sign;
 *  nor is a Mac's Command key with a sign that it takes to the phone (`withCommand`).
 *
 *  On number keys (`keyboard` null) a sign that they lack counts by its place where the key has one, as on a layout with
 *  the figures above its signs, but not with Shift held, which is for another sign then; Space has one place. */
function typedBy(
  b: KeyBindings,
  held: Held,
  code: string,
  mods: number,
  phone: Reached,
  sign: string,
  keyboard: Keyboard | null,
): Typed | null {
  const written = lineOf(b, code, mods, phone);
  const window = mods & ~MODS.shift;
  const key = strokeOfSign(sign, null);
  const has = keyboard === null ? key !== undefined && phone(key) : typesSign(keyboard.typing, sign);
  const withAlt = window === MODS.option || (window & ~MODS.ctrl) === MODS.alt;
  const made = withAlt && !/^[A-Za-z0-9]$/.test(sign) && has;
  const command = b.macos && window === MODS.meta && keyboard?.typing.ctrl !== undefined && withCommand(sign, code);
  if (written?.own === true || !(window === 0 || made || command)) {
    return null;
  }
  if (keyboard === null) {
    const byPlace = written !== undefined && (sign === " " || (mods & MODS.shift) === 0);
    return has || !byPlace ? { sign, presses: has, instead: undefined, command } : null;
  }
  const line = command ? lineOf(b, code, mods & ~MODS.meta, phone) : written;
  const { typing, names } = keyboard;
  const holds = (key: string | undefined) => held.holds((c) => key !== undefined && targetOf(b, c, 0, phone) === key);
  const modifiers = {
    shift: typing.shift.some((k) => holds(names[k])),
    ctrl: command || (typing.ctrl !== undefined && holds(names[typing.ctrl])),
    third: holds(names[typing.third]),
  };
  const stroke = strokeOfSign(sign, modifiers);
  if (stroke !== undefined && phone(stroke)) {
    return { sign, presses: true, instead: undefined, command };
  }
  const place = line === undefined ? -1 : names.indexOf(line.target);
  const aim = aimOf(typing, sign, place < 0 ? null : place, modifiers);
  return { sign, presses: aim !== null, instead: aim?.instead, command };
}

/** Whether a key held with `mods` does nothing while the phone has the keyboard and is kept from the browser all the same
 *  (`tap::idle`): its reload and its caret browsing, and, where a person reaches a keyboard with `letters`, Alt and the
 *  letters and figures held with it, which open a menu, go to the address or to another tab. */
function idle(code: string, mods: number, letters: boolean): boolean {
  const withAlt = letters && (mods & ~MODS.shift) === MODS.alt;
  return (
    (mods === 0 && (code === "F5" || code === "F7")) ||
    (withAlt && (LETTER_OR_FIGURE.test(code) || modifierOf(code) === MODS.alt))
  );
}

const NOTHING: KeyVerdict = { prevent: false, shortcut: null, send: [] };

/** What one key edge does (module head): `held` is updated. `phone`: the running phone, by the keys a person reaches on
 *  it, or null; `textFocus`: a text field has the keyboard; `keyboard`: the phone's own, where it has one that a person
 *  reaches (`keyboardOn`); `character`: what a press types (`characterOf`). */
export function verdict(
  b: KeyBindings,
  held: Held,
  code: string,
  down: boolean,
  repeat: boolean,
  phone: Reached | null,
  textFocus: boolean,
  keyboard: Keyboard | null = null,
  character?: string,
): KeyVerdict {
  if (!CODES.has(code)) {
    return { ...NOTHING, send: [] };
  }
  // a modifier key the map gives to the phone (a keyboard's Shift, Ctrl and Chr) is held there as any key is: it changes
  // no other key's line, and its key-up lets go of itself alone
  const own = (c: string) => phone !== null && targetOf(b, c, 0, phone) !== null;
  const before = held.owned(code, own, b.macos);
  held.edge(code, down);
  const mods = held.modsFor(code, own, b.macos);
  const types =
    phone !== null && character !== undefined && down && !textFocus
      ? typedBy(b, held, code, mods, phone, character, keyboard)
      : null;
  const presses = types?.presses ?? false;
  const phones =
    phone !== null &&
    !textFocus &&
    ((presses && types?.command === true) || claimedByPhone(b, held, code, phone, keyboard, presses));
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
  const send: PhoneCommand[] = [];
  // on a Mac an Option key takes a Control key that is held from the phone, and gives it back
  held.owned(code, own, b.macos).forEach(([c, is], i) => {
    if (before[i]?.[1] !== is && !(is && textFocus)) {
      send.push({ cmd: "key", code: c, mods: 0, down: is, repeat: false });
    }
  });
  if (!(down && textFocus)) {
    send.push({ cmd: "key", code, mods, down, repeat, ...(types && { typed: types.sign }) });
    if (down && b.macos && (mods & MODS.meta) !== 0 && modifierOf(code) === 0) {
      // the Command key keeps the key-up of a key held with it from every page
      send.push({ cmd: "key", code, mods, down: false, repeat: false });
    }
  }
  if (!down && (modifierOf(code) & (MODS.ctrl | MODS.meta)) !== 0 && !held.owns(code, own, b.macos)) {
    // Chromium drops a letter's key-up under either, and so may an OS shortcut: every held key lets go
    send.push({ cmd: "focus_lost" });
  }
  // a character is never the browser's, though the phone lacks it: it would search the page
  const bound =
    !textFocus && (types !== null || targetOf(b, code, mods, phone) !== null || idle(code, mods, keyboard !== null));
  // such a key-down while the phone has the keyboard is kept from the browser and remembered; a key-up only when its
  // press was (`Held.keep`): Space's key-up activates a focused button
  let prevent = bound;
  if (down) {
    if (bound) {
      held.keep(code);
    }
  } else {
    prevent = held.releaseKept(code);
  }
  const v: KeyVerdict = { prevent, shortcut: null, send };
  // a character the phone lacks, or an accent key: it types nothing, or, for another alphabet's letter, the Latin one
  // at its place
  if (types !== null && !repeat && (!types.presses || types.instead !== undefined)) {
    v.lacks = types.sign;
    if (types.instead !== undefined) {
      v.instead = types.instead;
    }
  }
  return v;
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
  const mac = onMac();
  const { platform = "" } = (globalThis as { navigator?: { platform?: string } }).navigator ?? {};
  const block = new NumberBlock();
  const key = (down: boolean) => (ev: Event) => {
    const k = ev as KeyboardEvent;
    const keyboard = core.face !== null && keyboardOn(core.face, core.status?.pose) !== null;
    const v = core.keyboard({
      code: block.codeOf(k, down, keyboard),
      down,
      repeat: k.repeat,
      textFocus: options.textFocus?.() ?? false,
      typed: down ? characterOf(k, mac) : undefined,
    });
    if (v.prevent) {
      k.preventDefault();
      if (down && bringsCtrl(k, platform)) {
        core.keyboard({ code: "ControlLeft", down: false, repeat: false, textFocus: false });
      }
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
