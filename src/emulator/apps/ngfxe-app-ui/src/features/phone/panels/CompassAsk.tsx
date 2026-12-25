// SPDX-License-Identifier: MPL-2.0
// The phone's compass asking to be turned: while its calibration runs (the status's `compass`), a bar at the stage's
// top right with the camera and microphone asks: "The phone asks to be turned" and the turn that answers it
// (`TurnControl`) on its line where they fit, as a toast's action stands, else under it at the end. It goes once the phone stops calibrating and no turn is under way.

import { CompassIcon } from "lucide-react";

import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";

import type { FaceSensor } from "../../../core/types";
import { useApp } from "../../../store/context";
import { TurnControl, useTurn } from "../../configuration";

/** The heading the turn starts from: the one set, else the part's own at power-on. */
function headingOf(sensors: readonly FaceSensor[] | undefined, set: Readonly<Record<string, number | undefined>>) {
  const h = sensors?.find((s) => s.name === "heading");
  return h === undefined ? null : (set[h.name] ?? h.default);
}

/** The bar; none where the phone does not ask and no turn runs. */
export function CompassAsk() {
  const phone = useApp((s) => s.phone);
  const turning = useTurn(phone?.key ?? "") !== null;
  const calibrating = phone?.status.compass === "calibrating";
  const from = phone ? headingOf(phone.face.sensors, phone.options.sensors) : null;
  if (!phone || from === null || (!calibrating && !turning)) return null;
  return (
    <div
      role="status"
      aria-label="The phone asks to be turned"
      className={cn(
        FLOATING,
        "pointer-events-auto flex min-h-0 w-full flex-wrap items-center gap-x-3 gap-y-2 overflow-y-auto border-warning/30 p-3 text-body",
      )}
      data-compass-ask=""
      data-toast-clear=""
    >
      <span className="flex min-w-0 items-center gap-2 font-medium">
        <CompassIcon className="size-icon-sm shrink-0 text-warning" aria-hidden="true" />
        The phone asks to be turned
      </span>
      <div className="ml-auto flex min-w-0 justify-end">
        <TurnControl phone={phone.key} from={from} label="Turn" />
      </div>
    </div>
  );
}
