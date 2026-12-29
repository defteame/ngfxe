// SPDX-License-Identifier: MPL-2.0
// Over a phone whose display is dark because a person switched something off while its processors run on, and only its
// power key does anything: a closed communicator whose telephone is off, or a phone that is off whole. What is off, and
// the key beside it.

import type { RefObject } from "react";

import { telephoneDark } from "../../../model/skin/power";
import { useApp, useAppStore } from "../../../store/context";
import type { AppState } from "../../../store/store";
import { StageNote } from "./StageNote";

/** What is off of the phone shown, where its power key would switch it on; null where nothing. */
const offOf = ({ phone: p }: AppState): string | null => {
  if (p?.state !== "running") return null;
  if (p.status.switched_off === true) return "phone";
  return telephoneDark(p) ? "telephone" : null;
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
    <StageNote
      box={box}
      variant="info"
      icon={false}
      centred
      acts={[
        {
          words: "Switch it on",
          act: () => {
            store.getState().runCommand("power");
            onPressed();
          },
        },
      ]}
      data-off-note={off}
    >
      The {off} is off.
    </StageNote>
  );
}
