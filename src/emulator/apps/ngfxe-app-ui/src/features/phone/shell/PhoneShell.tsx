// SPDX-License-Identifier: MPL-2.0
// The running phone's shell on a phone-shaped window (`docs/architecture/ui.md`, the shells), on the kit's frame: no
// bar over the stage; one bar under it (`./PhoneStatusLine.tsx`: the meters, then View and Menu, `./PhoneControls.tsx`,
// and the toggle, `./BarToggle.tsx`), which the toggle hides, giving its row to the stage (kept in this browser). On a
// sideways window no bar: the status over the controls in the stage's bottom right corner (`../stage/StageArea.tsx`),
// the toggle beside them. The menu is a sheet a finger drags (`./MenuSheet.tsx`).

import { AppFrame } from "@ngfxe/ui-kit/frame/AppFrame";

import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { stageControls } from "../registry/stage";
import { MenuSheet } from "./MenuSheet";
import type { ShellProps } from "./shellProps";
import { PhoneStatusLine } from "./PhoneStatusLine";

export function PhoneShell({
  phone,
  stage,
  overlays,
  focusStage,
  bars,
  immersive,
  barsTop,
  barsBottom,
  ownControls = false,
}: ShellProps) {
  const { turned } = useShellLayout();
  return (
    <AppFrame
      bars={bars.at}
      away={bars.away}
      topRef={barsTop}
      bottomRef={barsBottom}
      data-shell="phone"
      data-immersive={immersive}
      stage={stage}
      bottom={
        turned || ownControls ? null : (
          <PhoneStatusLine
            controls={stageControls("bar", phone).map((c) => (
              <c.View key={c.id} phone={phone} compact={false} place="bar" />
            ))}
          />
        )
      }
      overlays={
        <>
          <MenuSheet phone={phone} focusStage={focusStage} />
          {overlays}
        </>
      }
    />
  );
}
