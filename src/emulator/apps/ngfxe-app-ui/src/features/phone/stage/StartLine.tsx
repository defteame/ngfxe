// SPDX-License-Identifier: MPL-2.0
// In a display that stays dark for most of the phone's start (`../../../model/skin/power.ts`'s `startOf`): that the
// phone is starting, and how far it is by its own time, however fast the machine runs. It stands in the display in
// sight, closed or open, and goes with that display's first picture.

import { startOf, STARTS } from "../../../model/skin/power";
import { useApp } from "../../../store/context";
import styles from "./StartLine.module.css";

/** `at`: the display's box where it is drawn, CSS pixels. */
export function StartLine({ at }: { at: { x: number; y: number; w: number; h: number } | undefined }) {
  const far = useApp((s) => (s.phone === null ? null : startOf(s.phone)));
  if (far === null || at === undefined) return null;
  return (
    <div
      className={styles.line}
      style={{
        left: `${String(at.x)}px`,
        top: `${String(at.y)}px`,
        width: `${String(at.w)}px`,
        height: `${String(at.h)}px`,
      }}
      data-start-line={String(far)}
    >
      <span className={styles.words} role="status">
        {STARTS}
      </span>
      <span className={styles.track} aria-hidden="true">
        <span style={{ transform: `scaleX(${String(far / 100)})` }} />
      </span>
    </div>
  );
}
