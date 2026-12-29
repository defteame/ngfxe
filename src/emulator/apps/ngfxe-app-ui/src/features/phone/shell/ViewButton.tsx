// SPDX-License-Identifier: MPL-2.0
// View in the phone's bar (`./PhoneStatusLine.tsx`): its sheet, whose first rows are the ways the phone is shown
// (`./ViewSheet.tsx`).

import { EyeIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { usePhoneUi } from "../PhoneUi";
import { ViewSheet } from "./ViewSheet";

export function ViewButton() {
  const ui = usePhoneUi();
  const [view, setView] = useState(false);
  return (
    <>
      <Button
        variant="ghost"
        size="bar"
        data-stage-view=""
        aria-haspopup="dialog"
        aria-expanded={view}
        onClick={() => {
          setView(true);
        }}
      >
        <EyeIcon aria-hidden="true" />
        View
      </Button>
      <ViewSheet open={view} onOpenChange={setView} focusStage={ui.focusStage} />
    </>
  );
}
