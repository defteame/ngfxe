// SPDX-License-Identifier: MPL-2.0
// Over a phone that stays dark because its battery is too empty (`../../../model/status/emptyBattery.ts`): what is
// wrong, and the charger beside it; the charger in, that it charges, until the phone draws its first picture (its own
// battery as it charges). A phone takes most of a minute to that one, and doesn't switch itself on after it.

import type { RefObject } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

import { batteryNote, plugCharger } from "../../../model/status/emptyBattery";
import { useApp, useAppStore } from "../../../store/context";
import { StageNote } from "./StageNote";

/** The note over the phone (`box`: the phone's box, which it stands over); none while the menu's sheet lies over the
 *  page (`covered`). `onPlugged`: the charger is in by its button, which goes: the phone has the keys. */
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
  const note = useApp((s) =>
    s.phone?.state === "running" ? batteryNote(s.phone.status, s.pulse.guest_ms, s.phone.startAsk) : null,
  );
  const face = useApp((s) => s.phone?.face);
  if (note === null || covered || face === undefined) return null;
  const plug = note === "empty" ? plugCharger(face) : null;
  return (
    <StageNote box={box} data-battery-note={note}>
      <Callout variant={note === "empty" ? "warning" : "info"} {...(note === "empty" ? {} : { icon: false })}>
        <div className="flex flex-col items-start gap-2">
          <span role="status">
            {note === "empty"
              ? "The battery is empty."
              : "The battery is charging. Switch the phone on with its power key when it shows the battery."}
          </span>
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
