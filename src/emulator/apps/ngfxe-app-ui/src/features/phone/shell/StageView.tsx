// SPDX-License-Identifier: MPL-2.0
// The desktop stage's View menu, beside the size control at the end of the bar under the stage
// (`… │ View ▾ │ − Fit ▾ +`): the registry's `stage` placement (immersive view, look, views and Only this view, the
// stage's light) in the kit's menu on the bar's quiet button. It stands outside the element whose keys are the phone's,
// so keys are its own while it has focus; Escape on it gives the keyboard back to the phone, and its menu keeps the top
// bar's rule as it closes (`../menu/useBarMenu.ts`).

import { ChevronDownIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Menu, MenuContent, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { closedEscape, useBarMenu } from "../menu/useBarMenu";
import { usePhoneUi } from "../PhoneUi";
import { PlacedItems } from "./PlacedItems";

export function StageView() {
  const ui = usePhoneUi();
  const bar = useBarMenu();
  return (
    <div
      role="group"
      aria-label="View"
      className="flex shrink-0 items-center"
      onKeyDown={(e) => {
        if (closedEscape(e)) {
          e.preventDefault();
          ui.focusStage();
        }
      }}
    >
      <Menu>
        <MenuTrigger>
          <Button variant="ghost" size="bar" data-stage-view="" {...bar.button}>
            View <ChevronDownIcon aria-hidden="true" />
          </Button>
        </MenuTrigger>
        <MenuContent title="View" side="top" onCloseAutoFocus={bar.onCloseAutoFocus}>
          <PlacedItems placement="stage" />
        </MenuContent>
      </Menu>
    </div>
  );
}
