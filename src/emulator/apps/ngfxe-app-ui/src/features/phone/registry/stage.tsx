// SPDX-License-Identifier: MPL-2.0
// The running phone's stage controls, one registration each (`docs/architecture/ui.md#how-to-add`; the kit's registry
// slots): what draws it and where it stands: the end of the desktop's and tablet's bar under the stage (`end`: the View
// menu, the size control), the phone's bar on a phone's window (`bar`: beside its meters), and on a sideways phone's
// window the stage's bottom right corner (`aside`: under the phone's status). A shell lays a place out (`../shell/`); a
// control added here is in every place it names.

import type { Slot } from "@ngfxe/ui-kit/registry";
import type { PhoneSession } from "../../../store/store";
import { PhoneControls } from "../shell/PhoneControls";
import { StageView } from "../shell/StageView";
import { PhoneStatusLine } from "../shell/PhoneStatusLine";
import { SizeControl } from "../stage/SizeControl";

type StagePlace = "end" | "bar" | "aside";

/** What a stage control is drawn from: the running phone, whether the size control is folded into one button (no room
 *  for it whole), and its place. */
export interface StageProps {
  phone: PhoneSession;
  compact: boolean;
  place: StagePlace;
}

function View() {
  return <StageView />;
}
function Size({ phone, compact }: StageProps) {
  return <SizeControl phone={phone} compact={compact} />;
}
function Controls({ place }: StageProps) {
  return <PhoneControls shape={place === "bar" ? "bar" : "cluster"} />;
}
function Status() {
  return <PhoneStatusLine side />;
}

/** The stage controls, in order. */
export const STAGE: readonly Slot<StagePlace, StageProps>[] = [
  { id: "status", at: ["aside"], View: Status },
  { id: "view", at: ["end"], View },
  { id: "size", at: ["end"], View: Size },
  { id: "controls", at: ["bar", "aside"], View: Controls },
];
