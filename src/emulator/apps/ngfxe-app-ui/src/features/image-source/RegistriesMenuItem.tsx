// SPDX-License-Identifier: MPL-2.0
// The settings menu's *Registries…* (the desktop app's: a host that keeps its registries, `image_server`): it opens the
// registries' settings (`./ImageSourceDialog.tsx`). Nothing in a browser.

import { CloudDownloadIcon } from "lucide-react";

import { MenuItem } from "@ngfxe/ui-kit/components/menu";

import { hostCan } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";

export function RegistriesMenuItem() {
  const store = useAppStore();
  const kept = useApp((s) => hostCan(s, "image_server"));
  if (!kept) return null;
  return (
    <MenuItem
      data-setting="images"
      onSelect={() => {
        store.getState().openDialog("image-source");
      }}
    >
      <CloudDownloadIcon /> Registries…
    </MenuItem>
  );
}
