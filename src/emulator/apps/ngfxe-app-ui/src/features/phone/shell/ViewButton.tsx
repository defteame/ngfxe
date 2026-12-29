// SPDX-License-Identifier: MPL-2.0
// View in the phone's bar (`./PhoneStatusLine.tsx`), which opens its sheet (`./ViewSheet.tsx`). The bar is another one
// once the page is turned, so whether the sheet is open is the shell's (`./PhoneShell.tsx`), and a turn leaves it open.

import { EyeIcon } from "lucide-react";
import { createContext, useContext } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

/** Whether the View sheet is open, and what opens it. */
export const ViewOpenContext = createContext<{ open: boolean; onOpenChange: (open: boolean) => void } | null>(null);

export function ViewButton() {
  const view = useContext(ViewOpenContext);
  if (!view) throw new Error("no ViewOpenContext above");
  return (
    <Button
      variant="ghost"
      size="bar"
      data-stage-view=""
      aria-haspopup="dialog"
      aria-expanded={view.open}
      onClick={() => {
        view.onOpenChange(true);
      }}
    >
      <EyeIcon aria-hidden="true" />
      View
    </Button>
  );
}
