// SPDX-License-Identifier: MPL-2.0
// A segmented control: a choice of a few, side by side in one track, over a Radix radio group (`radiogroup` of
// `radio`s; one tab stop, arrow keys move the choice). Segments share the width equally, none narrower than its words
// and the space at their sides: 12 px, less in a window under 29 rem (464 px) whose row has no room for it. The track is
// the quiet tint (`--tint`, the same step on every surface) with no line; the chosen segment is a neutral thumb raised on
// it (`--thumb`, `--shadow-thumb`: no line of its own) with stronger words (blue is for a primary action, not a value),
// as the kit's tabs draw theirs. Two heights: the small control's, or a field's (`size="field"`). Each segment's hit area
// reaches the target's height and half the gap to each side, so neighbours meet and never overlap. Its width: the
// parent's layout, its words (`width="fit"`), the whole column (`"full"`), or a two-column form's choice width
// (`"field"`).
//
// `SegmentedTicks`: where each is on or off by itself (checkboxes), the same track and the same thumb under each that is
// on, with a tick, since the others say nothing of it; as wide as their words, on more lines where the row is short. One
// that is on and cannot go off (the last) keeps its full strength: it is what is shown.

import * as RadioGroupPrimitive from "@radix-ui/react-radio-group";
import { CheckIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

const HEIGHT = {
  default: "[--segmented-h:var(--spacing-control-sm)]",
  field: "[--segmented-h:var(--spacing-input)]",
} as const;

const WIDTH = {
  fit: "w-fit",
  full: "w-full",
  field: "w-full @lg:max-w-(--spacing-field)",
} as const;

/** A segment: its hit area is the target's height (the track's padding, 4 px, round it), the chosen one the thumb. */
const SEGMENT = [
  interactive({ focus: "inside", hit: true }),
  "after:-inset-x-px after:-inset-y-[max(var(--spacing-hit),calc((var(--spacing-target)-var(--segmented-h)+0.25rem)/2))]",
  "items-center justify-center rounded-sm text-body font-control whitespace-nowrap text-muted-foreground transition-[color,background-color,box-shadow] duration-(--dur-fast) select-none not-disabled:hover:text-foreground not-data-[state=checked]:not-disabled:hover:bg-track-hover data-[state=checked]:bg-thumb data-[state=checked]:font-strong data-[state=checked]:text-foreground data-[state=checked]:shadow-thumb not-data-[state=checked]:not-disabled:pressed:bg-pressed demo-hover:text-foreground not-data-[state=checked]:demo-hover:bg-track-hover",
];

function Segmented({
  className,
  size = "default",
  width,
  ...props
}: ComponentProps<typeof RadioGroupPrimitive.Root> & {
  size?: keyof typeof HEIGHT;
  width?: keyof typeof WIDTH;
}) {
  return (
    <RadioGroupPrimitive.Root
      data-slot="segmented"
      data-size={size}
      orientation="horizontal"
      className={cn(
        "grid h-(--segmented-h) min-w-0 auto-cols-words grid-flow-col gap-0.5 rounded-md bg-tint p-0.5",
        HEIGHT[size],
        width ? WIDTH[width] : null,
        className,
      )}
      {...props}
    />
  );
}

function SegmentedItem({ className, children, ...props }: ComponentProps<typeof RadioGroupPrimitive.Item>) {
  return (
    <RadioGroupPrimitive.Item
      data-slot="segmented-item"
      className={cn(SEGMENT, "inline-grid min-w-0 grid-cols-words", className)}
      {...props}
    >
      <span className="col-start-2 inline-flex items-center gap-1.5">{children}</span>
    </RadioGroupPrimitive.Item>
  );
}

function SegmentedTicks({
  className,
  size = "default",
  ...props
}: ComponentProps<"div"> & { size?: keyof typeof HEIGHT }) {
  return (
    <div
      role="group"
      data-slot="segmented-ticks"
      className={cn("flex min-w-0 flex-wrap gap-0.5 rounded-md bg-tint p-0.5", HEIGHT[size], className)}
      {...props}
    />
  );
}

function SegmentedTick({ className, on, children, ...props }: ComponentProps<"button"> & { on: boolean }) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={on}
      data-state={on ? "checked" : "unchecked"}
      data-slot="segmented-tick"
      className={cn(
        SEGMENT,
        "inline-flex h-[calc(var(--segmented-h)-0.25rem)] grow gap-1.5 px-3 data-[state=checked]:disabled:opacity-100",
        className,
      )}
      {...props}
    >
      {on ? <CheckIcon aria-hidden="true" className="size-icon-xs text-primary" /> : null}
      {children}
    </button>
  );
}

export { Segmented, SegmentedItem, SegmentedTick, SegmentedTicks };
