// SPDX-License-Identifier: MPL-2.0
// The phone's menus on the desktop's top bar (Phone, Emulator, View, Help; shadcn's menu bar): the registry's `menubar`
// placement (`../registry/commands.ts`) drawn by the kit's `MenubarBlocks`, each command with its shortcut as the core
// reports it. A menu's items are made when it opens. Arrow keys walk it, Escape closes it. A menu opened with the
// pointer gives the keyboard back to the phone as it closes, one opened from the keyboard to its title; an item that
// asked for a side menu section (Snapshots, Configuration, Keyboard map) leaves focus there. Where the core's host has
// them: its own file dialogs, the phone's folder opened, and its cameras and microphones switched while running
// (Emulator › Camera, Microphone). Where the app is hosted beside its landing site (`site`), Help's last item links
// back to it.
//
// On a narrow window (the menu a sheet, `shell.ts`'s `MENU`) a menu has no submenus: their items stand in the menu
// under their name, and no shortcut is shown. A menu starts 4 px below the bar's edge in both densities.

import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

import { MenubarBlocks } from "@ngfxe/ui-kit/components/commands";
import { Menubar, MenubarContent, MenubarMenu, MenubarTrigger } from "@ngfxe/ui-kit/components/menubar";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { belowBar } from "../../../shared/layout/barHeights";
import { useApp } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { MENUS, type Menu as MenuName } from "../registry/commands";
import { useItems } from "../registry/useItems";

function Menu({ title, children }: { title: string; children: ReactNode }) {
  const ui = usePhoneUi();
  const byPointer = useRef(false);
  // the menu's distance from its title, read once the title is laid out and again as the density changes its height
  const trigger = useRef<HTMLButtonElement>(null);
  const { density } = useShellLayout();
  const [offset, setOffset] = useState(4);
  useLayoutEffect(() => {
    setOffset(belowBar(trigger.current));
  }, [density]);
  return (
    <MenubarMenu>
      <MenubarTrigger
        ref={trigger}
        onPointerDown={() => {
          byPointer.current = true;
        }}
        onKeyDown={() => {
          byPointer.current = false;
        }}
      >
        {title}
      </MenubarTrigger>
      <MenubarContent
        sideOffset={offset}
        collisionPadding={8}
        className="max-w-[calc(100vw-1rem)]"
        onCloseAutoFocus={(e) => {
          // an item asked for a side menu section: the keyboard is there, and stays
          if (document.activeElement?.closest("[data-menu]")) {
            e.preventDefault();
            return;
          }
          if (byPointer.current) {
            e.preventDefault();
            ui.focusStage();
          }
        }}
      >
        {children}
      </MenubarContent>
    </MenubarMenu>
  );
}

/** A menu's blocks, made as it opens. */
function Blocks({ menu, narrow }: { menu: MenuName; narrow: boolean }) {
  return <MenubarBlocks blocks={useItems("menubar").filter((g) => g.menu === menu)} narrow={narrow} />;
}

export function MenuBar() {
  const running = useApp((s) => s.phone !== null);
  const narrow = useShellLayout().menu === "sheet";
  if (!running) return null;
  return (
    <Menubar aria-label="The phone's menus">
      {MENUS.map((m) => (
        <Menu key={m} title={m}>
          <Blocks menu={m} narrow={narrow} />
        </Menu>
      ))}
    </Menubar>
  );
}
