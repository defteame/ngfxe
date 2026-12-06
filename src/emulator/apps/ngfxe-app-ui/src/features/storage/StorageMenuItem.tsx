// SPDX-License-Identifier: MPL-2.0
// The Settings menu's *Storage…*: what ngfxe keeps here, with sizes, its leftovers and *Clear all data*
// (`./StorageDialog.tsx`). Always there, on Home and beside a running phone.

import { HardDriveIcon } from "lucide-react";

import { MenuItem } from "@ngfxe/ui-kit/components/menu";

import { useAppStore } from "../../store/context";

export function StorageMenuItem() {
  const store = useAppStore();
  return (
    <MenuItem
      data-setting="storage"
      onSelect={() => {
        store.getState().openDialog("storage");
      }}
    >
      <HardDriveIcon /> Storage…
    </MenuItem>
  );
}
