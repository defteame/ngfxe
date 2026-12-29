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
// A key that types a character goes by it, whatever the computer's layout. Where the phone lacks the character, the app's
// line says so (`../model/input/keyHints.ts`), since nothing on the phone shows why. The key that moves a phone's lid is
// the page's, wherever the phone's key map leaves it.

import { SHORTCUT_NAMES, bringsCtrl, characterOf, onMac } from "@ngfxe/core";

import { boundTo } from "@ngfxe/ui-kit/registry";
import type { Core, WindowCommand } from "../core/types";
import type { AppStore } from "../store/store";
import { hinter, hintOfLacks } from "../model/input/keyHints";
import { isModifier, routeFor } from "../model/input/keyRoute";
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
    const v = core.keyboard({ code: e.code, down, repeat: e.repeat, textFocus: route !== "phone", typed });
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
    }
    // the skin editor, open over a running phone, has keys of its own
    const own = down && !e.repeat && !v.prevent && s.editing === null ? boundTo(e, PHONE_PAGE_KEYS) : null;
    if (own !== null && APP_COMMANDS.execute(own, contextNow(store))) {
      e.preventDefault();
      action = own;
    }
    hint(hintOfLacks(v, p, s.keymap?.bindings));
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
