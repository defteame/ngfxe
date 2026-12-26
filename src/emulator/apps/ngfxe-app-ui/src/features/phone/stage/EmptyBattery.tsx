// SPDX-License-Identifier: MPL-2.0
// Over a phone that was asked to start and stays dark with its battery empty (`../../../model/status/emptyBattery.ts`),
// as a real one does: what is wrong, and the charger beside it. Gone once the charger is in (what the phone shows while
// it charges is its own) or the phone is on.

import type { RefObject } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

import { batteryEmpty, plugCharger } from "../../../model/status/emptyBattery";
import { useApp, useAppStore } from "../../../store/context";
import { StageNote } from "./StageNote";

/** The note over the phone (`box`: the phone's box, which it stands over); none while the menu's sheet lies over the
 *  page (`covered`). `onPlugged`: the charger is in by its button, which goes with the note: the phone has the keys. */
export function EmptyBattery({
  box,
  covered,
  onPlugged,
}: {
  box: RefObject<HTMLElement | null>;
  covered: boolean;
  onPlugged: () => void;
}) {
  const store = useAppStore();
  const empty = useApp((s) => s.phone?.state === "running" && batteryEmpty(s.phone.status, s.phone.startAsk));
  const face = useApp((s) => s.phone?.face);
  if (!empty || covered || face === undefined) return null;
  const plug = plugCharger(face);
  return (
    <StageNote box={box} data-battery-empty="">
      <Callout variant="warning">
        <div className="flex flex-col items-start gap-2">
          <span role="status">The battery is empty.</span>
          {plug === null ? null : (
            <Button
              variant="secondary"
              size="sm"
              className="pointer-events-auto"
              onClick={() => {
                store.getState().phoneCommand(plug);
                onPlugged();
              }}
            >
              Plug in the charger
            </Button>
          )}
        </div>
      </Callout>
    </StageNote>
  );
}
