// SPDX-License-Identifier: MPL-2.0
// The Settings menu, as on every ngfxe page: its button the settings' sign, the kit's menu (a dropdown under a hovering
// pointer, an action sheet under a finger) holding the appearance (`@ngfxe/brand/appearance`, kept per browser as every
// ngfxe page keeps it), then the page's licences, the build's notices beside it (a new tab).

import { Settings2Icon } from "lucide-react";
import type { ReactNode } from "react";

import { AppearanceMenuGroups } from "@ngfxe/brand/appearance";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

/** The build's notices, beside the page. */
const NOTICES = "/THIRD-PARTY-NOTICES.txt";

export function SettingsMenu(): ReactNode {
  return (
    <Menu>
      <Tip tip="Settings">
        <MenuTrigger>
          <Button variant="ghost" size="icon-sm" aria-label="Settings">
            <Settings2Icon />
          </Button>
        </MenuTrigger>
      </Tip>
      <MenuContent title="Settings">
        <AppearanceMenuGroups />
        <MenuSeparator />
        <MenuItem
          item="licences"
          onSelect={() => {
            window.open(NOTICES, "_blank", "noopener,noreferrer");
          }}
        >
          Licences
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
