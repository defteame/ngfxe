// SPDX-License-Identifier: MPL-2.0
// Where the phone's bar stands on a phone's window (`../../features/phone/shell/PhoneStatusLine.tsx`): always at the
// glass's own foot. A page that stands has it under the stage; one on its side, whoever turned it, has it along the
// side that is the glass's foot, a rail, so that nothing of it changes its place on the glass as the page turns.

import { useFrame } from "@ngfxe/ui-kit/frame";

import { useShellLayout } from "./ShellProvider";

/** The side of the page the bar is a rail at; null: it is the row under the stage. */
export type RailSide = "left" | "right";

export function useRail(): RailSide | null {
  const { turned } = useShellLayout();
  const { foot } = useFrame();
  if (!turned) return null;
  return foot === "left" ? "left" : "right";
}
