// SPDX-License-Identifier: MPL-2.0
// The bar beside the strip (`./CanvasBars.ts`), one row of floating units: the snapping's and mirror mode's split
// buttons and the view's menu. Under a finger the latches and the steps from point to point stand at the canvas's foot
// (`./CanvasFoot.tsx`), so this row wraps only beside a side panel shown over the canvas. One toolbar: a stop of Tab,
// the arrows along its buttons.

import { Toolbar } from "@ngfxe/ui-kit/components/toolbar";

import { MirrorButton } from "./MirrorButton";
import { SnapButton } from "./SnapButton";
import { ViewMenu } from "./ViewMenu";

/** The snapping's and mirror mode's split buttons and the view's menu, beside the strip. */
export function SnapMirrorBar() {
  return (
    <Toolbar
      label="Snap, mirror and view"
      data-canvas-bar="top"
      className="pointer-events-auto flex min-w-0 flex-wrap items-center gap-2"
    >
      <SnapButton />
      <MirrorButton />
      <ViewMenu />
    </Toolbar>
  );
}
