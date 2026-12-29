// SPDX-License-Identifier: MPL-2.0
// The words about a display that takes no touch (`./useUntouched.ts`), over it.

import styles from "./CloseUp.module.css";

/** The words; `worded`: buttons stand beside the display's own. */
export function UntouchedNote({ worded }: { worded: boolean }) {
  return (
    <div className={styles.hint} data-hint="untouched" role="status">
      {worded
        ? "This display takes no touch: use the arrows, and the four buttons beside its words"
        : "This display takes no touch: use the arrows"}
    </div>
  );
}
