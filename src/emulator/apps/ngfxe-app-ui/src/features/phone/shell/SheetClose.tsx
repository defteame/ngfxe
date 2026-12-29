// SPDX-License-Identifier: MPL-2.0
// The close of a sheet on a phone's window held sideways, for a phone with a wide display: the sheet has nearly all of
// its height, so there is little beside it to tap, and the page may lie turned in the window, where a pull down is not
// one on the screen. Any other phone's sheet goes by a pull alone.

import { XIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";

export function SheetClose({ onClose }: { onClose: () => void }) {
  return (
    <Button variant="ghost" size="icon-bar" aria-label="Close" data-sheet-close="" onClick={onClose}>
      <XIcon />
    </Button>
  );
}
