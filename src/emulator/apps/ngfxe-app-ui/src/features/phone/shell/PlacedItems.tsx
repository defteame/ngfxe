// SPDX-License-Identifier: MPL-2.0
// A placement of the registry (`../registry/commands.ts`) in the kit's `Menu` (a dropdown under a pointer, an action
// sheet under a finger or on a phone's window), drawn by `MenuBlocks`: the desktop stage's View menu, the phone sheet's
// ⋯, a tablet's menus. Made as the menu opens; flat, with no submenus (a submenu's items under its name).

import { MenuBlocks } from "@ngfxe/ui-kit/components/commands";
import type { Menu, Placement } from "../registry/commands";
import { useItems } from "../registry/useItems";

/** The items `placement` shows now (of `menu` alone, where given). */
export function PlacedItems({ placement, menu }: { placement: Placement; menu?: Menu }) {
  const blocks = useItems(placement, { flat: true });
  return <MenuBlocks blocks={menu === undefined ? blocks : blocks.filter((g) => g.menu === menu)} />;
}
