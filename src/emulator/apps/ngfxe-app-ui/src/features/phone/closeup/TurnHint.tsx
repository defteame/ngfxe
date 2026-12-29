// SPDX-License-Identifier: MPL-2.0
// The page's note under a phone that lies on its side while the page stands (`./useTurnHint.ts`): how it is held, the
// page turned with it for who holds the device so, and, where the system gives a page the device's sensor only at a
// tap, that the page may follow it.

import { useContext, type RefObject } from "react";

import { gravityAsks } from "@ngfxe/ui-kit/gravity";
import { useAppStore } from "../../../store/context";
import { NoteStripContext } from "../stage/NoteStrip";
import { StageNote } from "../stage/StageNote";
import { followPhone, turnRound } from "./turnActs";
import { useTurnHint } from "./useTurnHint";
import { FOLLOW, roundWords } from "./turnWords";

export function TurnHint({ box }: { box: RefObject<HTMLElement | null> }) {
  const store = useAppStore();
  const strip = useContext(NoteStripContext);
  const hint = useTurnHint();
  if (hint === "no" || (hint === "waits" && strip === null)) return null;
  return (
    <StageNote
      box={box}
      variant="info"
      style={hint === "waits" ? { visibility: "hidden" } : undefined}
      acts={[
        {
          words: roundWords(0),
          act: () => {
            turnRound(store.getState());
          },
        },
        ...(gravityAsks()
          ? [
              {
                words: FOLLOW,
                act: () => {
                  store.getState().noteTurnSeen();
                  followPhone(store.getState());
                },
              },
            ]
          : []),
      ]}
      data-hint="turn"
    >
      Hold it sideways
    </StageNote>
  );
}
