// SPDX-License-Identifier: MPL-2.0
// The page's key listeners (rules in `../model/input/keyRoute.ts`): `keydown` and `keyup` on the window in the capture
// phase, before any control sees them; `blur` and `visibilitychange`, on which every held phone key lets go (and the
// kept state is written when the page is hidden: a hidden tab may be closed or discarded next). Not `pagehide`: the
// page ends its core then (`./leave.ts`). The page's own key comes first: Ctrl K (⌘K on a Mac) opens the command
// palette unless a dialog is open; it is taken before the phone's routing, so it never presses a phone key, and kept
// from the browser (whose Ctrl K is its search). Every key runs its command by its id through the app's command service
// (`./commands.ts`): the page's own as `PAGE_KEYS` binds them, a window command by the name the core's key map gives
// the key.
//
// On a phone with a keyboard a key goes by the character it types, whatever the computer's layout. One that the phone's
// keyboard lacks is said on the hint line, since nothing on the phone shows why the key did nothing; the letters of
// another alphabet, which type the Latin ones at their place, once for a phone. An accent key types nothing: a browser
// tells neither which accent it is nor the letter with it, so the line says where the phone has them. A phone that is
// written on with a pen has no key for a letter at all, and says so once. One that stands closed over its keyboard has
// the keys of a telephone: a letter presses none of them, since the word is meant for the keyboard inside, and the line
// says what to do; a line that a person wrote for the key counts as ever. The key that moves a phone's lid is the
// page's, wherever the phone's key map leaves it.

import { ACCENT, SHORTCUT_NAMES, bringsCtrl, characterOf, onMac } from "@ngfxe/core";

import { boundTo } from "@ngfxe/ui-kit/registry";
import type { Core, Face, KeyVerdict, WindowCommand } from "../core/types";
import type { AppStore, PhoneSession } from "../store/store";
import { isModifier, routeFor } from "../model/input/keyRoute";
import { keyboardInside, OPEN_TO_TYPE } from "../model/skin/inside";
import { hasTypingKeys, keyInfo } from "../model/skin/keys";
import { APP_COMMANDS, contextNow } from "./commands";
import { PAGE_KEYS, PHONE_PAGE_KEYS } from "./paletteCommands";

const COMMANDS: ReadonlySet<string> = new Set(SHORTCUT_NAMES);

/** A shortcut's name as a window command (none for a name this app does not know). */
function windowCommand(name: string): WindowCommand | undefined {
  return COMMANDS.has(name) ? (name as WindowCommand) : undefined;
}

/** Whether a phone's text is written on its display alone. */
const isWrittenOn = (face: Pick<Face, "names" | "displays">): boolean =>
  face.displays.some((d) => d.touch === true) && !hasTypingKeys(face);

/** What an accent key is answered with: the phone lists the letters with accents when its Chr key is tapped alone. */
function accentWords({ names, typing }: Pick<Face, "names" | "typing">): string {
  const third = typing === undefined ? undefined : keyInfo(names[typing.third] ?? "")?.label;
  const how = third === undefined ? "" : `: tap the phone's ${third} key and choose the letter`;
  return `An accent key types nothing here${how}`;
}

/** Installs the listeners on a window; returns their removal. */
export function installKeys(store: AppStore, core: Core, win: Window = window): () => void {
  const doc = win.document;
  const { platform } = win.navigator;
  const mac = onMac();
  /** The phone whose person was told of another alphabet's letters, or that it has no letter keys. */
  let told: string | null = null;
  const sayLacks = ({ lacks, instead }: KeyVerdict, phone: string, face: Face) => {
    if (lacks === undefined || (instead !== undefined && told === phone)) return;
    if (instead !== undefined) told = phone;
    const typed = instead === undefined ? "" : `: the key typed ${instead}`;
    const text = lacks === ACCENT ? accentWords(face) : `This phone's keyboard has no ${lacks}${typed}`;
    store.getState().showNotice({ text, error: false });
  };
  const sayWrittenOn = (typed: string | undefined, phone: string) => {
    if (typed === undefined || !/^\p{L}$/u.test(typed) || told === phone) return;
    told = phone;
    store.getState().showNotice({ text: "This phone has no letter keys: write on its display", error: false });
  };

  /** Whether a key-down types a letter on a phone whose keyboard is inside. */
  const lettersInside = (e: KeyboardEvent, typed: string | undefined, phone: Pick<PhoneSession, "face" | "pose">) =>
    typed !== undefined &&
    /^\p{L}$/u.test(typed) &&
    !e.ctrlKey &&
    !e.metaKey &&
    keyboardInside(phone) &&
    store.getState().keymap?.own.includes(e.code) !== true;

  const onKey = (e: KeyboardEvent, down: boolean) => {
    const s = store.getState();
    const p = s.phone;
    if (!p || e.code === "" || e.code === "Unidentified" || e.isComposing) return;
    let route = down ? routeFor(doc.activeElement, doc, e.code) : "phone";
    if (route === "none" && isModifier(e.code)) route = "shortcuts";
    if (route === "none") {
      s.noteKey({ code: e.code, down, repeat: e.repeat, route, prevented: false, action: "-" });
      return;
    }
    const typed = down ? characterOf(e, mac) : undefined;
    const inside = route === "phone" && down && lettersInside(e, typed, p);
    const v = core.keyboard({ code: e.code, down, repeat: e.repeat, textFocus: route !== "phone" || inside, typed });
    let action = "-";
    const command = v.shortcut === null ? undefined : windowCommand(v.shortcut);
    if (command !== undefined && down) {
      e.preventDefault();
      action = `shortcut ${command}`;
      APP_COMMANDS.execute(command, contextNow(store));
    } else if (v.prevent && route === "phone") {
      e.preventDefault();
      action = "phone";
      if (down && bringsCtrl(e, platform)) {
        core.keyboard({ code: "ControlLeft", down: false, repeat: false, textFocus: false });
      }
    } else if (inside) {
      if (!e.repeat) s.showNotice({ text: OPEN_TO_TYPE, error: false });
    } else if (route === "phone" && !e.ctrlKey && !e.metaKey && isWrittenOn(p.face)) sayWrittenOn(typed, p.key);
    // the skin editor, open over a running phone, has keys of its own
    const own = down && !e.repeat && !v.prevent && s.editing === null ? boundTo(e, PHONE_PAGE_KEYS) : null;
    if (own !== null && APP_COMMANDS.execute(own, contextNow(store))) {
      e.preventDefault();
      action = own;
    }
    sayLacks(v, p.key, p.face);
    s.noteKey({ code: e.code, down, repeat: e.repeat, route, prevented: e.defaultPrevented, action });
  };
  const keydown = (e: KeyboardEvent) => {
    const own = e.repeat ? null : boundTo(e, PAGE_KEYS);
    if (own !== null && APP_COMMANDS.execute(own, contextNow(store))) {
      e.preventDefault();
      store
        .getState()
        .noteKey({ code: e.code, down: true, repeat: false, route: "page", prevented: true, action: own });
      return;
    }
    onKey(e, true);
  };
  const keyup = (e: KeyboardEvent) => {
    onKey(e, false);
  };
  const lost = (why: string) => {
    const s = store.getState();
    if (!s.phone) return;
    core.focusLost();
    s.noteKey({ code: "", down: false, repeat: false, route: why, prevented: false, action: "lost" });
  };
  const blur = () => {
    lost("blur");
  };
  const visibility = () => {
    if (!doc.hidden) return;
    lost("hidden");
    if (store.getState().phone) core.command({ cmd: "persist" });
  };

  win.addEventListener("keydown", keydown, true);
  win.addEventListener("keyup", keyup, true);
  win.addEventListener("blur", blur);
  doc.addEventListener("visibilitychange", visibility);
  return () => {
    win.removeEventListener("keydown", keydown, true);
    win.removeEventListener("keyup", keyup, true);
    win.removeEventListener("blur", blur);
    doc.removeEventListener("visibilitychange", visibility);
  };
}
