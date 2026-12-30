// SPDX-License-Identifier: MPL-2.0
// The phone's compass asking to be turned while its calibration runs (the status's `compass`), in the page's one place
// for such words (`./NoteStrip.tsx`), with the turn that answers it (`TurnControl`). It goes once the phone stops
// calibrating and no turn is under way.

import { CompassIcon } from "lucide-react";

import type { FaceSensor } from "../../../core/types";
import { useApp } from "../../../store/context";
import { TurnControl, useTurn } from "../../configuration";
import { StageNote } from "./StageNote";

/** The heading the turn starts from: the one set, else the part's own at power-on. */
function headingOf(sensors: readonly FaceSensor[] | undefined, set: Readonly<Record<string, number | undefined>>) {
  const h = sensors?.find((s) => s.name === "heading");
  return h === undefined ? null : (set[h.name] ?? h.default);
}

/** None where the phone does not ask and no turn runs. */
export function CompassNote() {
  const phone = useApp((s) => s.phone);
  const turning = useTurn(phone?.key ?? "") !== null;
  const calibrating = phone?.status.compass === "calibrating";
  const from = phone ? headingOf(phone.face.sensors, phone.options.sensors) : null;
  if (!phone || from === null || (!calibrating && !turning)) return null;
  return (
    <StageNote
      rank="media"
      room="clear"
      icon={<CompassIcon className="size-icon-sm text-warning" aria-hidden="true" />}
      control={<TurnControl phone={phone.key} from={from} label="Turn" bar />}
      data-compass-ask=""
    >
      The phone asks to be turned
    </StageNote>
  );
}
