// SPDX-License-Identifier: MPL-2.0
// The pointer's readout at the canvas's foot (`./pixels.ts`).

import { useEffect, useRef, type RefObject } from "react";
import { cn } from "@ngfxe/ui-kit/utils";

/** The readout's element: its words written by the canvas as the pointer moves (through `writeRef`:
 *  `readoutWords`' words, empty while the pointer is off the canvas). */
export function Readout({
  writeRef,
  className,
}: {
  writeRef: RefObject<((words: string) => void) | null>;
  className?: string;
}) {
  const el = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    writeRef.current = (words) => {
      if (el.current !== null) el.current.textContent = words;
    };
    return () => {
      writeRef.current = null;
    };
  }, [writeRef]);
  return (
    <span
      ref={el}
      className={cn("text-note whitespace-nowrap text-muted-foreground tabular-nums", className)}
      data-pointer-readout=""
    />
  );
}
