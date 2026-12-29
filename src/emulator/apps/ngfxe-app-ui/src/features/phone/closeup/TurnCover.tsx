// SPDX-License-Identifier: MPL-2.0
// Over the keys of a phone close up while its page says that it lies turned (`./TurnHint.tsx`).

import type { PointerEvent } from "react";

import styles from "./CloseUp.module.css";

/** Over the phone while the words are: the first tap is theirs. */
export function TurnCover() {
  const stop = (e: PointerEvent) => {
    e.stopPropagation();
  };
  return <div className={styles.cover} data-turn-cover="" aria-hidden="true" onPointerDown={stop} onPointerUp={stop} />;
}
