// SPDX-License-Identifier: MPL-2.0
// On a display that takes no touch, once it was pressed (`./useUntouched.ts`): what to press instead, as the display
// reads, along its lower edge and beside the words it has for its keys. It answers a press and goes: it takes no room
// of the phone's, covers no key and has no press of its own.

import { Fragment } from "react";

import type { CloseUpFacts } from "../../../model/skin/closeUp";
import type { Box } from "../../../model/skin/scene";
import styles from "./UntouchedNote.module.css";
import { untouchedWords, type Instead } from "./untouchedWords";

/** `at`: the display's box where it is drawn, CSS pixels. */
export function UntouchedNote({ at, display, by }: { at: Box; display: CloseUpFacts["display"]; by: Instead }) {
  return (
    <div
      className={styles.edge}
      style={{
        left: `${String(at.x)}px`,
        top: `${String(at.y)}px`,
        width: `${String((at.w * (display.w - display.commands)) / display.w)}px`,
        height: `${String(at.h)}px`,
      }}
      data-hint="untouched"
    >
      <p className={styles.words} role="status">
        {untouchedWords(by, at.h).map((said, i) => (
          <Fragment key={said}>
            {i > 0 ? " " : null}
            <span>{said}</span>
          </Fragment>
        ))}
      </p>
    </div>
  );
}
