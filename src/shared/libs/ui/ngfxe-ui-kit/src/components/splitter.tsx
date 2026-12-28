// SPDX-License-Identifier: MPL-2.0
// A splitter between two panes: ARIA's window splitter, a focusable separator whose value is the size of the pane it
// sizes, in CSS pixels. A one-pixel line (its edge) in the border's colour, the ring's while the pointer is on it,
// while it is held and while the keyboard is on it, the focus ring lying over it then, so the two make one bar. Its hit
// band is wider than the line: 8 px under a fine pointer, a finger's target where a finger can touch. Dragged by a
// pointer; the arrow keys along it move it a step (Shift: four), Home and End to its least and its most size; a
// double-click asks for the usual size back (`onReset`). `orientation` is the line's: `vertical` stands between a pane
// at the left and one at the right.

import { useRef, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";

import { pointOf } from "../frame";
import { cn } from "../utils";
import { interactive } from "./interactive";

/** A pointer holding the splitter: which, where it started along the splitter's axis, and the size then. */
interface Hold {
  readonly id: number;
  readonly from: number;
  readonly start: number;
}

function Splitter({
  label,
  orientation = "vertical",
  value,
  min,
  max,
  onChange,
  pane = "before",
  step = 16,
  onReset,
  controls,
  className,
}: {
  /** Its name, said for it: what it resizes. */
  label: string;
  orientation?: "vertical" | "horizontal";
  /** The size of the pane it sizes, CSS pixels. */
  value: number;
  min: number;
  max: number;
  onChange: (size: number) => void;
  /** Where the pane it sizes stands: before it (at its left, or above it) or after it. */
  pane?: "before" | "after";
  /** A key's move, CSS pixels. */
  step?: number;
  /** A double-click: the usual size asked back. */
  onReset?: () => void;
  /** The pane it sizes, by its id. */
  controls?: string;
  className?: string;
}): ReactNode {
  const hold = useRef<Hold | null>(null);
  const vertical = orientation === "vertical";
  const least = Math.min(min, max);
  const most = Math.max(min, max);
  const clamp = (v: number) => Math.round(Math.min(most, Math.max(least, v)));
  // the pane grows as the splitter moves away from it
  const sign = pane === "before" ? 1 : -1;
  const along = (e: Parameters<typeof pointOf>[0]) => (vertical ? pointOf(e).x : pointOf(e).y);
  const end = (e: PointerEvent<HTMLDivElement>) => {
    if (hold.current?.id !== e.pointerId) return;
    hold.current = null;
    e.currentTarget.removeAttribute("data-dragging");
  };
  return (
    <div
      role="separator"
      aria-label={label}
      aria-orientation={orientation}
      aria-valuenow={clamp(value)}
      aria-valuemin={Math.round(least)}
      aria-valuemax={Math.round(most)}
      aria-controls={controls}
      tabIndex={0}
      data-slot="splitter"
      className={cn(
        interactive({ focus: "outside" }),
        "relative z-(--z-raised) shrink-0 touch-none border-border transition-colors duration-(--dur-fast) select-none after:absolute hover:border-ring focus-visible:border-ring data-dragging:border-ring demo-focus:border-ring",
        // the hit band: 8 px, a finger's target where a finger can touch (`--spacing-hit` above 0)
        vertical
          ? "w-px cursor-col-resize border-l after:inset-y-0 after:left-1/2 after:w-[max(calc(var(--spacing)*2),min(var(--spacing-target),1000*var(--spacing-hit)))] after:-translate-x-1/2"
          : "h-px cursor-row-resize border-t after:inset-x-0 after:top-1/2 after:h-[max(calc(var(--spacing)*2),min(var(--spacing-target),1000*var(--spacing-hit)))] after:-translate-y-1/2",
        className,
      )}
      onPointerDown={(e) => {
        if (e.button !== 0 || hold.current !== null) return;
        // the press's own focus left to it (a pointer's: no ring drawn); nothing selected or scrolled under the drag
        // (`select-none`, `touch-none`)
        e.currentTarget.setPointerCapture(e.pointerId);
        e.currentTarget.setAttribute("data-dragging", "");
        hold.current = { id: e.pointerId, from: along(e), start: value };
      }}
      onPointerMove={(e) => {
        const h = hold.current;
        if (h?.id !== e.pointerId) return;
        const size = clamp(h.start + sign * (along(e) - h.from));
        if (size !== Math.round(value)) onChange(size);
      }}
      onPointerUp={end}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onDoubleClick={() => onReset?.()}
      onKeyDown={(e: KeyboardEvent<HTMLDivElement>) => {
        const by = e.shiftKey ? step * 4 : step;
        const [less, more] = vertical ? ["ArrowLeft", "ArrowRight"] : ["ArrowUp", "ArrowDown"];
        let size: number;
        if (e.key === less) size = clamp(value - sign * by);
        else if (e.key === more) size = clamp(value + sign * by);
        else if (e.key === "Home") size = clamp(least);
        else if (e.key === "End") size = clamp(most);
        else return;
        e.preventDefault();
        e.stopPropagation();
        if (size !== Math.round(value)) onChange(size);
      }}
    />
  );
}

export { Splitter };
