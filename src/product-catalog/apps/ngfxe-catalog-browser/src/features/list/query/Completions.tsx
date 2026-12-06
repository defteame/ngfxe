// SPDX-License-Identifier: MPL-2.0
// The query box's completions under it: a listbox the box owns (`aria-activedescendant`), so the focus stays in the
// box while the arrows move through it, and a press on an option leaves the focus there.

import type { ReactNode } from "react";

import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { MENU_ITEM } from "@ngfxe/ui-kit/components/menu-row";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";

export interface Completion {
  /** What goes in the box. */
  insert: string;
  label: string;
  /** Its count or kind, at the end. */
  detail: string;
}

/** An option's id in the list `id`. */
export const optionId = (id: string, i: number): string => `${id}-${i}`;

export function Completions({
  id,
  options,
  at,
  onTake,
  onPoint,
}: {
  id: string;
  options: readonly Completion[];
  /** The option the keys are on. */
  at: number;
  onTake: (i: number) => void;
  onPoint: (i: number) => void;
}): ReactNode {
  return (
    <ul
      id={id}
      role="listbox"
      aria-label="Completions"
      className={cn(
        "absolute inset-x-0 top-full z-(--z-popover) mt-1 flex max-h-80 flex-col overflow-y-auto overscroll-contain p-1",
        FLOATING,
      )}
    >
      {options.map((option, i) => (
        <li
          key={option.insert}
          id={optionId(id, i)}
          role="option"
          aria-selected={i === at}
          // the box keeps its focus; a finger's drag scrolls the list and takes nothing
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => onTake(i)}
          onPointerMove={() => onPoint(i)}
          // the kit's menu row, the keys' option highlighted as a menu's
          data-highlighted={i === at ? "" : undefined}
          className={cn(MENU_ITEM, "gap-3")}
        >
          <span className="min-w-0 truncate font-mono" title={option.label}>
            {option.label}
          </span>
          {/* the pressed ground leaves the muted words under 4.5:1 in the light mode */}
          <span
            className={cn(
              "ml-auto shrink-0 text-note tabular-nums",
              i === at ? "text-foreground" : "text-muted-foreground",
            )}
          >
            <CodeWords>{option.detail}</CodeWords>
          </span>
        </li>
      ))}
    </ul>
  );
}
