// SPDX-License-Identifier: MPL-2.0
// The running phone's shell on a phone-shaped window (`docs/architecture/ui.md`, the shells), on the kit's frame: no
// bar over the stage; one bar at the glass's own foot (`./PhoneStatusLine.tsx`: the meters, then the controls,
// `../registry/stage.tsx`), under the stage on a page that stands and along its side on one that lies, which the arrow in
// its corner hides (`./BarCorner.tsx`), giving its room to the stage. The menu is a sheet a finger drags
// (`./MenuSheet.tsx`), and so is View (`./ViewSheet.tsx`): both are the shell's, not the bar's, and stay open while the
// page is turned.

import { useMemo, useState } from "react";

import { AppFrame } from "@ngfxe/ui-kit/frame/AppFrame";

import { useRail } from "../../../shared/layout/rail";
import { stageControls } from "../registry/stage";
import { MenuSheet } from "./MenuSheet";
import { BarCorner } from "./BarCorner";
import type { ShellProps } from "./shellProps";
import { PhoneStatusLine } from "./PhoneStatusLine";
import { ViewOpenContext } from "./ViewButton";
import { ViewSheet } from "./ViewSheet";

export function PhoneShell({ phone, stage, overlays, focusStage, bars, immersive }: ShellProps) {
  const rail = useRail();
  const bar = <PhoneStatusLine controls={stageControls("bar", { phone })} />;
  const [viewOpen, setViewOpen] = useState(false);
  const view = useMemo(() => ({ open: viewOpen, onOpenChange: setViewOpen }), [viewOpen]);
  return (
    <ViewOpenContext value={view}>
      <AppFrame
        away={!bars.shown}
        data-shell="phone"
        data-immersive={immersive}
        stage={stage}
        bottom={rail === null ? bar : null}
        side={rail === null ? null : { at: rail, bar }}
        corner={<BarCorner />}
        overlays={
          <>
            <MenuSheet phone={phone} focusStage={focusStage} />
            <ViewSheet {...view} focusStage={focusStage} />
            {overlays}
          </>
        }
      />
    </ViewOpenContext>
  );
}
