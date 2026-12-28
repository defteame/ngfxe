// SPDX-License-Identifier: MPL-2.0
// Open or Close, on a phone that opens (a face whose shown position has a next one, `../../../model/skin/views.ts`'s
// `nextMove`): one quiet button that takes the phone's next position, beside View in every shell, the first of the
// stage's controls. The same is in the Phone menu and the palette, and on the phone's picture where its skin has the
// place to grab. It says what a press does. Both words' room is kept, so the bar's controls stand still as it changes.

import { FoldVerticalIcon, UnfoldVerticalIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { ClusterButton } from "@ngfxe/ui-kit/components/control-cluster";
import { nextMove, OPEN } from "../../../model/skin/views";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { closedEscape } from "../menu/useBarMenu";

/** The button: in a bar (`bar`), or in the cluster of a sideways window (`cluster`); `icon`: beside its word. None on a
 *  phone that does not open. */
export function PoseSwitch({ shape = "bar", icon = true }: { shape?: "bar" | "cluster"; icon?: boolean }) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const face = useApp((s) => s.phone?.face);
  const pose = useApp((s) => s.phone?.pose);
  const move = face === undefined ? null : nextMove({ face, pose });
  if (move === null) return null;
  const Icon = move.id === OPEN ? UnfoldVerticalIcon : FoldVerticalIcon;
  const press: Pick<ComponentProps<"button">, "aria-label" | "onClick" | "onKeyDown"> = {
    "aria-label": move.title,
    onClick: (e) => {
      store.getState().setPose(move.to);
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
      {icon ? <Icon aria-hidden="true" /> : null}
      <span className="grid text-center">
        {move.words.map((w) => (
          <span key={w} className={w === move.word ? "col-start-1 row-start-1" : "invisible col-start-1 row-start-1"}>
            {w}
          </span>
        ))}
      </span>
    </>
  );
  return shape === "bar" ? (
    <Button variant="ghost" size="bar" data-pose-switch={move.id} {...press}>
      {words}
    </Button>
  ) : (
    <ClusterButton data-pose-switch={move.id} {...press}>
      {words}
    </ClusterButton>
  );
}
