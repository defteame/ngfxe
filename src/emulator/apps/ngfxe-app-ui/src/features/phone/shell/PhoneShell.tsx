// SPDX-License-Identifier: MPL-2.0
// The running phone's shell on a phone-shaped window (`docs/architecture/ui.md`, the shells), on the kit's frame: no
// bar over the stage; one bar at the glass's own foot (`./PhoneStatusLine.tsx`: the meters, then the controls,
// `../registry/stage.tsx`, and the toggle, `./BarToggle.tsx`), under the stage on a page that stands and along its side on
// one that lies, which the toggle hides, giving its room to the stage (kept in this browser). The menu is a sheet a
// finger drags (`./MenuSheet.tsx`).

import { AppFrame } from "@ngfxe/ui-kit/frame/AppFrame";

import { useRail } from "../../../shared/layout/rail";
import { stageControls } from "../registry/stage";
import { MenuSheet } from "./MenuSheet";
import type { ShellProps } from "./shellProps";
import { PhoneStatusLine } from "./PhoneStatusLine";

export function PhoneShell({ phone, stage, overlays, focusStage, bars, immersive, barsTop, barsBottom }: ShellProps) {
  const rail = useRail();
  const bar = <PhoneStatusLine controls={stageControls("bar", { phone })} />;
  return (
    <AppFrame
      bars={bars.at}
      away={bars.away}
      topRef={barsTop}
      bottomRef={barsBottom}
      data-shell="phone"
      data-immersive={immersive}
      stage={stage}
      bottom={rail === null ? bar : null}
      side={rail === null ? null : { at: rail, bar }}
      overlays={
        <>
          <MenuSheet phone={phone} focusStage={focusStage} />
          {overlays}
        </>
      }
    />
  );
}
