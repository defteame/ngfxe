// SPDX-License-Identifier: MPL-2.0

import { MARK_WEIGHT } from "../../../model/skin/marks";
import styles from "./CloseUp.module.css";

/** A sign in lines, `d` in a box of 24 units, `size` CSS pixels. */
export function SignLines({ d, size, weight = MARK_WEIGHT }: { d: string; size: number; weight?: number }) {
  return (
    <svg
      className={styles.lines}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      strokeWidth={weight}
      aria-hidden="true"
    >
      <path d={d} />
    </svg>
  );
}
