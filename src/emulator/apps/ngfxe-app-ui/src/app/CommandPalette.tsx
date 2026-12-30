// SPDX-License-Identifier: MPL-2.0
// The command palette: Ctrl K (⌘K), or the top bar's hint. Every command is one the app already has (a store action, in
// the menus' words, with its shortcut), so the palette adds no behaviour. It shows the palette placement of the app's
// command service (`./commands.ts`): the page's own (`./paletteCommands.tsx`) and, with a phone running, the running
// phone's (`../features/phone/registry/commands.ts`, the registrations behind the top bar's menus). The kit draws it
// (`@ngfxe/ui-kit/patterns/command-palette`); a row runs its command by its id, with the state of the moment it runs.

import { useEffect, useRef } from "react";

import { CommandPalette as Palette } from "@ngfxe/ui-kit/patterns/command-palette";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { samePlaced, type Placed } from "@ngfxe/ui-kit/registry";
import { useApp, useAppSame, useAppStore } from "../store/context";
import { askedSection } from "../features/phone/menu/menuFocus";
import { useFullOffered } from "../features/phone/immersive";
import type { AppState } from "../store/store";
import { APP_COMMANDS, PALETTE_HEADINGS } from "./commands";

/** Nothing placed: the palette closed. */
const NONE: readonly Placed[] = [];

export function CommandPalette() {
  const store = useAppStore();
  const open = useApp((s) => s.palette);
  // the palette is not a menu: never in a narrow window's form (each size its own row), and no project link in it
  const full = useFullOffered();
  const ctx = (s: AppState) => ({ s, full, narrow: false, links: null });
  // the commands are made while the palette is open, and drawn again only when what it shows changes
  const placed = useAppSame((s) => (s.palette ? APP_COMMANDS.placed("palette", ctx(s)) : NONE), samePlaced);
  // the menu's section requests when the palette opened: one more means this palette's command asked for a section
  const asked = useRef(0);
  // whether one of its commands ran
  const ran = useRef(false);
  useEffect(() => {
    if (!open) return;
    asked.current = store.getState().menu.asked;
    ran.current = false;
  }, [open, store]);
  const giveBack = useOpenerFocus(open);
  return (
    <Palette
      open={open}
      onOpenChange={(o) => {
        store.getState().setPalette(o);
      }}
      onCloseAutoFocus={(e) => {
        // closed with no command run: back to what had the keyboard, on the page or the phone
        if (!ran.current) {
          giveBack(e);
          if (e.defaultPrevented) return;
        }
        // back to the phone when nothing else took the keyboard (a dialog the command opened focuses itself), or to the
        // header of the menu section the command asked for with a key
        const st = store.getState();
        if (st.phone && st.dialog === null) {
          e.preventDefault();
          const header = st.menu.asked !== asked.current ? askedSection() : null;
          (header ?? document.querySelector<HTMLElement>("[data-phone-keys]"))?.focus({ preventScroll: true });
        }
      }}
      placed={placed}
      headings={PALETTE_HEADINGS}
      onRun={(id) => {
        ran.current = true;
        APP_COMMANDS.execute(id, ctx(store.getState()), "palette");
      }}
    />
  );
}
