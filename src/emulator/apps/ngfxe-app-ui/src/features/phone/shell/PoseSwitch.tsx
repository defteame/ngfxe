// SPDX-License-Identifier: MPL-2.0
// The lid of a phone that opens (a face whose shown position has a next one, `../../../model/skin/views.ts`'s
// `nextMove`): one quiet button that takes the phone's next position, beside View in every shell, the first of the
// stage's controls. The same is in the Phone menu and the palette, and at the lid's edge on the phone's picture where its
// skin has the place (`../stage/LidEdge.tsx`). Its word is what moves (*Lid*) and its sign the open phone, the same both
// ways, so the bar's controls stand still as it changes; its name and tooltip say what a press does.
//
// Where it stands out (`told`: `./lid.ts`) it is in the accent colour, and its word says in full what it does where there
// is the room. It is never filled: nothing in a bar is.

import type { ComponentProps } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { MOVE_KEY, nextMove } from "../../../model/skin/views";
import { useApp, useAppStore } from "../../../store/context";
import { LidIcon } from "../LidIcon";
import { usePhoneUi } from "../PhoneUi";
import { closedEscape } from "../menu/useBarMenu";
import { takeMove } from "./takeMove";

/** The button; `told`: it stands out; `whole`: with room to say in full what it does then. None on a phone that does not
 *  open. */
export function PoseSwitch({ told, whole = told }: { told: boolean; whole?: boolean }) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const face = useApp((s) => s.phone?.face);
  const pose = useApp((s) => s.phone?.pose);
  const waits = useApp((s) => s.phone?.poseWaits != null);
  const move = face === undefined ? null : nextMove({ face, pose });
  if (move === null) return null;
  const press: Pick<
    ComponentProps<"button">,
    "aria-label" | "aria-keyshortcuts" | "aria-pressed" | "onClick" | "onKeyDown"
  > = {
    "aria-label": move.title,
    "aria-keyshortcuts": MOVE_KEY,
    // pressed while the phone starts: it moves as the phone runs
    "aria-pressed": waits ? true : undefined,
    onClick: (e) => {
      takeMove(store, move);
      // a pointer's click: the keyboard back to the phone
      if (e.detail > 0) ui.focusStage();
    },
    onKeyDown: (e) => {
      if (closedEscape(e)) {
        e.preventDefault();
        ui.focusStage();
      }
    },
  };
  const words = (
    <>
      <LidIcon aria-hidden="true" />
      {whole ? move.title : move.word}
    </>
  );
  return (
    <Tip tip={`${move.title} (${MOVE_KEY})`}>
      <Button
        variant={told ? "primary-ghost" : "ghost"}
        size="bar"
        data-pose-switch={move.id}
        data-told={told ? "" : undefined}
        {...press}
      >
        {words}
      </Button>
    </Tip>
  );
}
