// SPDX-License-Identifier: MPL-2.0
// The desktop stage's View menu, beside the size control at the end of the bar under the stage
// (`… │ View ▾ │ − Fit ▾ +`): the registry's `stage` placement (immersive view, look, views and Only this view, the
// stage's light) in the kit's menu on the bar's quiet button. It stands outside the element whose keys are the phone's,
// so keys are its own while it has focus; Escape on it, and a pointer-opened menu as it closes, give the keyboard back
// to the phone.

import { ChevronDownIcon } from "lucide-react";
import { useRef } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Menu, MenuContent, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { usePhoneUi } from "../PhoneUi";
import { PlacedItems } from "./PlacedItems";

export function StageView() {
  const ui = usePhoneUi();
  const byPointer = useRef(false);
  return (
    <div
      role="group"
      aria-label="View"
      className="flex shrink-0 items-center"
      onPointerDown={() => {
        byPointer.current = true;
      }}
      onKeyDown={(e) => {
        byPointer.current = false;
        // Escape on the closed button gives the keyboard back to the phone (an open menu takes its own first)
        if (e.key === "Escape" && (e.target as HTMLElement).getAttribute("aria-expanded") !== "true") {
          e.preventDefault();
          ui.focusStage();
        }
      }}
    >
      <Menu>
        <MenuTrigger>
          <Button variant="ghost" size="bar" data-stage-view="">
            View <ChevronDownIcon aria-hidden="true" />
          </Button>
        </MenuTrigger>
        <MenuContent
          title="View"
          side="top"
          onCloseAutoFocus={(e) => {
            if (!byPointer.current) return;
            e.preventDefault();
            ui.focusStage();
          }}
        >
          <PlacedItems placement="stage" />
        </MenuContent>
      </Menu>
    </div>
  );
}
