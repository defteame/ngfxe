// SPDX-License-Identifier: MPL-2.0
// The app's command service (`@ngfxe/ui-kit/registry`), the page's scopes and the running phone's in one: Home's while
// no phone runs, the phone's while one does, the page's own always (`./paletteCommands.tsx`,
// `../features/phone/registry/commands.ts`). The palette shows its placement under the menus' headings in order; a key
// runs a command by its name (the core's key map binds the phone's, `PAGE_KEYS` the page's own); a row or an item runs
// one by its id, with the context of the moment it runs (`contextNow` outside a render).

import { createCommandService } from "@ngfxe/ui-kit/registry";
import { MENUS, PHONE_SCOPE, type Ctx, type Menu, type Placement } from "../features/phone/registry/commands";
import { aroundNow } from "../features/phone/registry/useItems";
import type { AppStore } from "../store/store";
import { HOME_SCOPE, PAGE_SCOPE, type PageMenu } from "./paletteCommands";

/** The app's commands. */
export const APP_COMMANDS = createCommandService<Ctx, Placement, Menu | PageMenu>([
  HOME_SCOPE,
  PHONE_SCOPE,
  PAGE_SCOPE,
]);

/** The palette's headings in order: the running phone's menus', else Home's own and *Go to*; then Help (a running
 *  phone's menu's, else Home's quick guide); the appearance's last. */
export const PALETTE_HEADINGS: readonly (Menu | PageMenu)[] = [
  ...MENUS.filter((m) => m !== "Help"),
  "Start new",
  "Start",
  "Phone instances",
  "Go to",
  "Help",
  "Appearance",
];

/** What a command reads, made now from the store and the window (for a key, outside a render). */
export function contextNow(store: AppStore): Ctx {
  const s = store.getState();
  return { ...aroundNow(s), s };
}
