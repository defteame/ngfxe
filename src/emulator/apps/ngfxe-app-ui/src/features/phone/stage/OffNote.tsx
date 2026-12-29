// SPDX-License-Identifier: MPL-2.0
// Over a phone whose display is dark because a person switched something off while its processors run on, and only its
// power key does anything: a closed communicator whose telephone is off, or a phone that is off whole. What is off, and
// the key beside it.

import type { RefObject } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Callout } from "@ngfxe/ui-kit/components/form";

import { powerKeyOf } from "../../../model/skin/keys";
import { powerWaits } from "../../../model/skin/power";
import { useApp, useAppStore } from "../../../store/context";
import type { AppState } from "../../../store/store";
import { StageNote } from "./StageNote";

/** What is off of the phone shown, where its power key would switch it on; null where nothing. */
const offOf = ({ phone: p }: AppState): string | null => {
  if (p?.state !== "running") return null;
  if (p.status.switched_off === true) return "phone";
  const telephone =
    p.status.powered &&
    p.status.telephone === false &&
    p.telephoneTo == null &&
    powerKeyOf(p.face) === "telephone" &&
    powerWaits(p) === null;
  return telephone ? "telephone" : null;
};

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
  const off = useApp(offOf);
  if (off === null || covered) return null;
  return (
    <StageNote box={box} data-off-note={off}>
      <Callout variant="info" icon={false}>
        <div className="flex flex-col items-center gap-2 text-center">
          <span role="status">The {off} is off.</span>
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
