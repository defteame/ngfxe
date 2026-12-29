// SPDX-License-Identifier: MPL-2.0
// What a phone close up says as it fills the screen (`./useFullScreen.ts`).

import styles from "./CloseUp.module.css";

/** Said as full screen begins; `esc`: the phone has an Esc key, which the computer's is outside full screen. */
export function FullNote({ esc }: { esc: boolean }) {
  return (
    <div className={styles.hint} data-hint="untouched" role="status">
      {`${esc ? "Esc leaves full screen; the phone's own Esc is its key left of 1" : "Esc leaves full screen"}. The menus are at the top edge`}
    </div>
  );
}
