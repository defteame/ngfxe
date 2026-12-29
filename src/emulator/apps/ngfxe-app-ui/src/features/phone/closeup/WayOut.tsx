// SPDX-License-Identifier: MPL-2.0
// The way out of full screen that a phone close up shows for a while (`./useFullScreen.ts`).

import { Minimize2Icon } from "lucide-react";

import type { Box } from "../../../model/skin/scene";
import { useAppStore } from "../../../store/context";
import { setImmersiveFrom } from "../immersive";
import styles from "./CloseUp.module.css";

/** The way out of full screen, over the head of the display (`at`). */
export function WayOut({ at }: { at: Box }) {
  const store = useAppStore();
  return (
    <button
      type="button"
      className={styles.out}
      data-way-out=""
      style={{ left: `${String(at.x + at.w / 2)}px`, top: `${String(at.y + 8)}px` }}
      onPointerDown={(e) => {
        e.stopPropagation();
      }}
      onClick={() => {
        setImmersiveFrom(store.getState(), false);
      }}
    >
      <Minimize2Icon className="size-icon-sm" aria-hidden="true" />
      Leave full screen
      <kbd className="rounded-sm border border-edge px-1 font-mono text-micro text-muted-foreground">Esc</kbd>
    </button>
  );
}
