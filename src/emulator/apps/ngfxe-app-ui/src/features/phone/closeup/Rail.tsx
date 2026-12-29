// SPDX-License-Identifier: MPL-2.0
// The page's own controls at the left of the whole phone held sideways on a phone's window, at the same end of the page as
// among the keys of a close up (`./CloseUp.tsx`).

import type { Tool } from "../../../model/skin/closeUp";
import { nextMove } from "../../../model/skin/views";
import type { PhoneSession } from "../../../store/store";
import styles from "./CloseUp.module.css";
import { ToolButton } from "./ToolButton";

/** The controls at the left of the whole phone: its view, its lid, the app. */
export function Rail({ phone, focus }: { phone: PhoneSession; focus: () => void }) {
  const move = nextMove(phone);
  const tools: readonly Tool[] = ["view", ...(move === null ? [] : (["lid"] as const)), "app"];
  return (
    <div className={styles.rail} data-rail="">
      {tools.map((id) => (
        <ToolButton key={id} id={id} box={null} letters={false} move={move} onLetters={focus} focus={focus} />
      ))}
    </div>
  );
}
