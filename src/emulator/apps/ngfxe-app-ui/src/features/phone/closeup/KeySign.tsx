// SPDX-License-Identifier: MPL-2.0

import { HANDSET } from "../../../model/skin/handset";
import { keyInfo } from "../../../model/skin/keys";
import { CHEVRON, markLines } from "../../../model/skin/marks";
import styles from "./CloseUp.module.css";
import { SignLines } from "./SignLines";

/** A key's sign alone, `size` CSS pixels, the handset in the colour of what it does; nothing where the list of keys
 *  gives it none. */
export function KeySign({ name, size }: { name: string; size: number }) {
  const mark = keyInfo(name)?.mark;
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
  return <SignLines d={markLines(mark)} size={size} />;
}
