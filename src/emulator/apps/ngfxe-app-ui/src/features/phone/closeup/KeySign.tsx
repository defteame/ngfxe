// SPDX-License-Identifier: MPL-2.0

import { HANDSET } from "../../../model/skin/handset";
import type { Mark } from "../../../model/skin/keys";
import { CHEVRON, markFilled, markLines } from "../../../model/skin/marks";
import styles from "./CloseUp.module.css";
import { SignLines } from "./SignLines";

/** A key's sign alone, `size` CSS pixels wide, the handset in the colour of what it does; nothing for a bar and for a key
 *  without one. `ink`: its top and bottom in its box of 24, for a sign no higher than what is drawn of it. */
export function KeySign({
  mark,
  size,
  ink = [0, 24],
}: {
  mark: Mark | undefined;
  size: number;
  ink?: readonly [number, number];
}) {
  if (mark === undefined || mark === "bar") return null;
  if (mark === "call" || mark === "end")
    return (
      <svg
        className={mark === "call" ? styles.call : styles.end}
        width={size}
        height={size}
        viewBox="0 0 24 24"
        aria-hidden="true"
      >
        <path d={HANDSET} transform={mark === "call" ? "rotate(45 12 12)" : undefined} />
      </svg>
    );
  if (mark === "up" || mark === "down" || mark === "left" || mark === "right")
    return <SignLines d={CHEVRON[mark]} size={size} />;
  if (!markFilled(mark)) return <SignLines d={markLines(mark)} size={size} />;
  const [top, foot] = ink;
  return (
    <svg
      className={styles.fill}
      width={size}
      height={((foot - top) * size) / 24}
      viewBox={`0 ${String(top)} 24 ${String(foot - top)}`}
      aria-hidden="true"
    >
      <path d={markLines(mark)} />
    </svg>
  );
}
