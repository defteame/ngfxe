// SPDX-License-Identifier: MPL-2.0
// Over a communicator that is closed with its telephone switched off: its cover display is dark then, though the phone
// runs, and only its power key does anything. What it is, and the key beside it.

import type { RefObject } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

import { powerKeyOf } from "../../../model/skin/keys";
import { powerWaits } from "../../../model/skin/power";
import { useApp, useAppStore } from "../../../store/context";
import type { AppState } from "../../../store/store";
import { StageNote } from "./StageNote";

/** Whether the phone shown is dark because its telephone is off, and its power key would switch it on. */
const dark = ({ phone: p }: AppState): boolean =>
  p?.state === "running" &&
  p.status.powered &&
  p.status.telephone === false &&
  p.telephoneTo == null &&
  powerKeyOf(p.face) === "telephone" &&
  powerWaits(p) === null;

export function OffNote({
  box,
  covered,
  onPressed,
}: {
  box: RefObject<HTMLElement | null>;
  covered: boolean;
  onPressed: () => void;
}) {
  const store = useAppStore();
  const off = useApp(dark);
  if (!off || covered) return null;
  return (
    <StageNote box={box} data-off-note="">
      <Callout variant="info" icon={false}>
        <div className="flex flex-col items-center gap-2 text-center">
          <span role="status">The telephone is off.</span>
          <Button
            variant="secondary"
            size="sm"
            className="pointer-events-auto"
            onClick={() => {
              store.getState().runCommand("power");
              onPressed();
            }}
          >
            Switch it on
          </Button>
        </div>
      </Callout>
    </StageNote>
  );
}
