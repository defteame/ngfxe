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
// On a phone with a keyboard a key goes by the character it types, whatever the computer's layout. A key that doesn't
// type it there is answered on the app's line (`../model/input/keyHints.ts`), since nothing on the phone shows why. A
// phone that stands closed over its keyboard has the keys of a telephone: a letter presses none of them, since the word
// is meant for the keyboard inside, and the line says what to do; a line that a person wrote for the key counts as ever.
// The key that moves a phone's lid is the page's, wherever the phone's key map leaves it.

import { SHORTCUT_NAMES, bringsCtrl, characterOf, onMac } from "@ngfxe/core";

import { boundTo } from "@ngfxe/ui-kit/registry";
import type { Core, WindowCommand } from "../core/types";
import type { AppStore, PhoneSession } from "../store/store";
import { hintOfLacks, hintOfPen, hinter } from "../model/input/keyHints";
import { isModifier, routeFor } from "../model/input/keyRoute";
import { keyboardInside, OPEN_TO_TYPE } from "../model/skin/inside";
import { APP_COMMANDS, contextNow } from "./commands";
import { PAGE_KEYS, PHONE_PAGE_KEYS } from "./paletteCommands";

const COMMANDS: ReadonlySet<string> = new Set(SHORTCUT_NAMES);

/** A shortcut's name as a window command (none for a name this app does not know). */
function windowCommand(name: string): WindowCommand | undefined {
  return COMMANDS.has(name) ? (name as WindowCommand) : undefined;
}

/** Installs the listeners on a window; returns their removal. */
export function installKeys(store: AppStore, core: Core, win: Window = window): () => void {
  const doc = win.document;
  const { platform } = win.navigator;
  const mac = onMac();
  const hint = hinter((text) => {
    store.getState().showNotice({ text, error: false });
  });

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
    } else if (route === "phone" && !e.ctrlKey && !e.metaKey) hint(hintOfPen(typed, p.face));
    // the skin editor, open over a running phone, has keys of its own
    const own = down && !e.repeat && !v.prevent && s.editing === null ? boundTo(e, PHONE_PAGE_KEYS) : null;
    if (own !== null && APP_COMMANDS.execute(own, contextNow(store))) {
      e.preventDefault();
      action = own;
    }
    hint(hintOfLacks(v, p.face, s.keymap?.bindings));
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
