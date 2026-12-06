// SPDX-License-Identifier: MPL-2.0
// The desktop app's update setting in the Settings menu: after a rule, *Update check* with what it does under it, and
// *Update to …* while one is out. Nothing in a browser.

import { DownloadIcon } from "lucide-react";

import { UPDATE_WORDS } from "@ngfxe/brand/update";
import { MenuCheckboxItem, MenuItem, MenuLabel, MenuSeparator } from "@ngfxe/ui-kit/components/menu";

import { askUpdate, useUpdates } from "./useUpdates";

export function UpdateSettings() {
  const status = useUpdates();
  if (status?.current == null || status.phase.state === "off") return null;
  const p = status.phase;
  return (
    <>
      <MenuSeparator />
      <MenuLabel>{UPDATE_WORDS.label}</MenuLabel>
      <MenuCheckboxItem
        checked={status.check}
        data-setting="updates"
        note={UPDATE_WORDS.settingNote}
        onSelect={() => {
          void askUpdate({ do: "check", on: !status.check });
        }}
      >
        {UPDATE_WORDS.setting}
      </MenuCheckboxItem>
      {p.state === "available" ? (
        <MenuItem
          data-update-menu=""
          onSelect={() => {
            void askUpdate(p.manual === null ? { do: "download" } : { do: "page" });
          }}
        >
          <DownloadIcon /> {UPDATE_WORDS.menuUpdate(p.version)}
        </MenuItem>
      ) : null}
    </>
  );
}
