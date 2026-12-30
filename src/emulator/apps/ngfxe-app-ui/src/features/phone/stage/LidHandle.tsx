// SPDX-License-Identifier: MPL-2.0
// The handle of a phone's lid: one more of the buttons beside the case (`../closeup/EdgePills.module.css`), at the
// middle of the edge that takes the lid (`./LidEdge.tsx`), filled while that edge has the pointer, the focus or a finger.
// Until the lid was used so once, what it does stands beside it in words. It takes nothing itself: the edge does, there too.

import { Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { useLaid } from "@ngfxe/ui-kit/frame";

import type { LidEdge } from "../../../model/skin/lidEdge";
import styles from "../closeup/EdgePills.module.css";
import { pageSide } from "../closeup/EdgePills";
import { LidIcon } from "../LidIcon";

export function LidHandle({
  edge: { side, handle: at, on, lines },
  lit,
  down,
  named,
  words,
}: {
  edge: LidEdge;
  /** The edge has the pointer, the focus or a finger; `down`: it is pressed. */
  lit: boolean;
  down: boolean;
  /** Its words are shown as a tooltip. */
  named: boolean;
  words: string;
}) {
  const { turn } = useLaid();
  return (
    <Tooltip open={named && lines === 0}>
      <TooltipTrigger asChild>
        <span
          className={styles.button}
          style={{ left: at.x, top: at.y, width: at.w, height: at.h }}
          data-lid-handle={side}
          data-own-place=""
          data-told={lines > 0 ? "" : undefined}
          data-on={on === "page" ? undefined : on}
          data-lit={lit ? "" : undefined}
          data-down={down ? "" : undefined}
          aria-hidden="true"
        >
          <span className={styles.ground} />
          <LidIcon className={styles.lid} style={turn === 0 ? undefined : { rotate: `${String(-turn)}deg` }} />
          {lines === 0 ? null : (
            <span
              className={styles.words}
              data-lid-told=""
              data-lines={lines}
              data-before={side === "left" ? "" : undefined}
            >
              {lines === 1 ? words : words.replace(" ", "\n")}
            </span>
          )}
        </span>
      </TooltipTrigger>
      <TooltipContent side={pageSide(side, turn)}>{words}</TooltipContent>
    </Tooltip>
  );
}
