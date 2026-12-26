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

import * as RadioGroupPrimitive from "@radix-ui/react-radio-group";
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
      className={cn(
        interactive({ focus: "inside", hit: true }),
        // the track's padding (4 px) round the item: its band reaches the target's height
        "after:-inset-x-px after:-inset-y-[max(var(--spacing-hit),calc((var(--spacing-target)-var(--segmented-h)+0.25rem)/2))]",
        "inline-grid min-w-0 grid-cols-words items-center justify-center rounded-sm text-body font-control whitespace-nowrap text-muted-foreground transition-[color,background-color,box-shadow] duration-(--dur-fast) select-none not-disabled:hover:text-foreground not-data-[state=checked]:not-disabled:hover:bg-track-hover data-[state=checked]:bg-thumb data-[state=checked]:font-strong data-[state=checked]:text-foreground data-[state=checked]:shadow-thumb not-data-[state=checked]:not-disabled:pressed:bg-pressed demo-hover:text-foreground not-data-[state=checked]:demo-hover:bg-track-hover",
        className,
      )}
      {...props}
    >
      <span className="col-start-2 inline-flex items-center gap-1.5">{children}</span>
    </RadioGroupPrimitive.Item>
  );
}

export { Segmented, SegmentedItem };
