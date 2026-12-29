// SPDX-License-Identifier: MPL-2.0
// The handle of a phone's lid: one more of the buttons beside the case (`../closeup/EdgePills.module.css`), at the
// middle of the edge that takes the lid (`./LidEdge.tsx`), filled while that edge has the pointer, the focus or a finger.
// Until the lid was used so once, what it does stands beside it in words. It takes nothing itself.

import { Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { useLaid } from "@ngfxe/ui-kit/frame";

import type { Side } from "../../../model/skin/lidEdge";
import type { Box } from "../../../model/skin/scene";
import styles from "../closeup/EdgePills.module.css";
import { pageSide } from "../closeup/EdgePills";
import { LidIcon } from "../LidIcon";

/** What the button and its words take beside the case, in one line and in two, CSS pixels. */
const ONE_LINE = 76;
const TWO_LINES = 58;

export function LidHandle({
  side,
  at,
  beside,
  lit,
  down,
  told,
  named,
  words,
}: {
  side: Side;
  /** Its box in the scene. */
  at: Box;
  /** What there is from the button's edge at the case to the stage's, CSS pixels. */
  beside: number;
  /** The edge has the pointer, the focus or a finger; `down`: it is pressed. */
  lit: boolean;
  down: boolean;
  /** Its words stand beside it: the lid was not used so yet. */
  told: boolean;
  /** Its words are shown as a tooltip. */
  named: boolean;
  words: string;
}) {
  const { turn } = useLaid();
  const level = side === "top" || side === "bottom";
  // beside a phone that lies on its side the words would not be the page's way up, or have no room
  const lines = !told || turn !== 0 ? 0 : level || beside >= ONE_LINE ? 1 : beside >= TWO_LINES ? 2 : 0;
  return (
    <Tooltip open={named && lines === 0}>
      <TooltipTrigger asChild>
        <span
          className={styles.button}
          style={{ left: at.x, top: at.y, width: at.w, height: at.h }}
          data-lid-handle={side}
          data-told={lines > 0 ? "" : undefined}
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
