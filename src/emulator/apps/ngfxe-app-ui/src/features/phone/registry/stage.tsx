// SPDX-License-Identifier: MPL-2.0
// The running phone's stage controls, one registration each (`docs/architecture/ui.md#how-to-add`; the kit's registry
// slots): what draws it, where it stands and whether it shows: the end of the desktop's and tablet's bar under the
// stage (`end`), or the phone's bar on a phone's window (`bar`, after its meters). A shell lays a place out
// (`../shell/`); a control added here is in every place it names. The order is this list's in every place and for every
// phone: a phone has no place of its own for any of them, and only the lid is not on all, where it doesn't open. How a
// phone is shown is no control here: View begins with it (`./commands.ts`), for a phone with more than one way. What the
// phone's bar has room for is `../../../shared/layout/line.ts`'s. What hides the bar is no control of the phone's
// (`../shell/BarCorner.tsx`).

import { useContext } from "react";

import { slotsIn, type Slot } from "@ngfxe/ui-kit/registry";

import { nextMove } from "../../../model/skin/views";
import type { AppState, PhoneSession } from "../../../store/store";
import { AppButton } from "../shell/AppButton";
import { lidTold } from "../shell/lid";
import { PoseSwitch } from "../shell/PoseSwitch";
import { StageView } from "../shell/StageView";
import { LineContext } from "../shell/usePhoneLine";
import { ViewButton } from "../shell/ViewButton";
import { SizeControl } from "../stage/SizeControl";

export type StagePlace = "end" | "bar";

/** What a stage control is drawn from: the running phone, whether the controls that fold are (no room for them whole),
 *  its place, and whether it stands out. */
export interface StageProps {
  phone: PhoneSession;
  compact: boolean;
  place: StagePlace;
  /** The person is pointed at it (`StageControl.told`). */
  told: boolean;
}

/** What says whether a control shows: the running phone. */
export interface StageNow {
  readonly phone: Parameters<typeof nextMove>[0];
}

/** A stage control's registration: the kit's slot, whether it shows now (none: always), whether it is a group of its own
 *  (a rule before it at the desktop's bar's end), and whether it stands out now, in whatever place it is (none: never;
 *  `../shell/StageItem.tsx`): one nobody would look for, until it was used once in this browser (`UiSlice.used`). */
export type StageControl = Slot<StagePlace, StageProps> & {
  shows?: (now: StageNow) => boolean;
  apart?: boolean;
  told?: (s: AppState) => boolean;
};

/** The lid in the phone's bar: its whole words where there is room for them (`../../../shared/layout/line.ts`). */
function BarMove({ told }: { told: boolean }) {
  return <PoseSwitch told={told} whole={useContext(LineContext)?.whole ?? false} />;
}
function Move({ place, told }: StageProps) {
  return place === "bar" ? <BarMove told={told} /> : <PoseSwitch told={told} />;
}
function View({ place }: StageProps) {
  return place === "bar" ? <ViewButton /> : <StageView />;
}
function Size({ phone, compact }: StageProps) {
  return <SizeControl phone={phone} compact={compact} />;
}

/** The stage controls, in order. */
export const STAGE: readonly StageControl[] = [
  { id: "move", at: ["end", "bar"], View: Move, shows: ({ phone }) => nextMove(phone) !== null, told: lidTold },
  { id: "view", at: ["end", "bar"], View },
  { id: "size", at: ["end"], View: Size, apart: true },
  { id: "app", at: ["bar"], View: AppButton },
];

/** The stage controls that stand in a place now, in order. */
export function stageControls(place: StagePlace, now: StageNow): StageControl[] {
  return slotsIn(place, STAGE).filter((c) => c.shows?.(now) ?? true);
}
