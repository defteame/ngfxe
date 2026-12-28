// SPDX-License-Identifier: MPL-2.0
// The running phone while it is off for a change of its memory card (`../../../store/files.ts`): over its screen, what is
// being done, the line *Phone content* says too, with its spinner. Its screens are dark meanwhile, as a phone's are with
// its battery out (the stage darkens them: `cardOffScreens`). Gone once the card is changed: the phone then starts again
// by itself, and its state says so.

import type { RefObject } from "react";

import { Callout, Spinner } from "@ngfxe/ui-kit/components/form";

import { useApp } from "../../../store/context";
import { StageNote } from "./StageNote";

/** What darkens the phone's screens while it is off for its card, on the phone's box: every screen's drawing black. */
export const cardOffScreens = "[&_[data-lcd]]:brightness-0 [&_[data-sub-display]]:brightness-0";

/** What is being done to the card while the running phone is off for it; null otherwise. */
export function useCardOff(): string | null {
  return useApp((s) => (s.phone?.off === true ? s.cardDoing : null));
}

/** The note over the phone (`box`: the phone's box, which it is drawn in) while it is off for its card; none while the
 *  menu's sheet lies over the page (`covered`), the phone dimmed under it, where *Phone content* says it in the sheet. */
export function CardOff({ box, covered }: { box: RefObject<HTMLElement | null>; covered: boolean }) {
  const doing = useCardOff();
  if (doing === null || covered) return null;
  return (
    <StageNote box={box} data-card-off="">
      <Callout variant="primary" icon={<Spinner />} role="status">
        {doing}
      </Callout>
    </StageNote>
  );
}
