// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's small form and display pieces (MIT, new-york-v4): Input (`mono` for a typed number or path, `size="sm"`
// in a row), Textarea, Label (muted; `tone="foreground"` for an option's own words, `size="note"` for a sub-label),
// Kbd, Separator (`length="short"`: a bar's divider), Progress, Spinner, Skeleton, and Callout (the Alert's look: a
// problem shown where it is, its variant's icon before the words).
//
// shadcn/ui's notice, as its licence asks:
//
// ```text
// Copyright (c) 2023 shadcn
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
// ```

import * as LabelPrimitive from "@radix-ui/react-label";
import * as ProgressPrimitive from "@radix-ui/react-progress";
import * as SeparatorPrimitive from "@radix-ui/react-separator";
import { cva, type VariantProps } from "class-variance-authority";
import { InfoIcon, Loader2Icon, OctagonAlertIcon, TriangleAlertIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

/** A field: its edge at the control level (3:1), a step up and the hover step under the pointer, the recipe's ring on
 *  its edge (red while invalid), the destructive edge while invalid. */
const FIELD = cn(
  interactive({ focus: "field", icon: "none", dim: false }),
  "w-full min-w-0 rounded-md border border-input bg-transparent text-field transition-[color,border-color] placeholder:text-muted-foreground not-disabled:hover:overlay-hover not-disabled:not-aria-invalid:hover:border-input-hover disabled:opacity-(--opacity-disabled) aria-invalid:border-destructive",
);

const inputVariants = cva([FIELD, "px-3"], {
  variants: {
    /** A number, a path, a code typed: the code's face. */
    mono: { true: "font-mono", false: "" },
    /** A field's height, or a row's (32 px). */
    size: { default: "h-input", sm: "h-control-sm" },
  },
  defaultVariants: { mono: false, size: "default" },
});

function Input({
  className,
  type,
  mono,
  size,
  ...props
}: Omit<ComponentProps<"input">, "size"> & VariantProps<typeof inputVariants>) {
  return <input type={type} data-slot="input" className={cn(inputVariants({ mono, size }), className)} {...props} />;
}

/** A tall text's least height: half the window, at most 460 px. */
const TALL = "min-h-[min(var(--view-h)*0.52,460px)]";

const textareaVariants = cva([FIELD, "px-3 py-2"], {
  variants: {
    /** Text, or code (a key map, a log): the code's face at the note's size. */
    variant: { text: "", code: "font-mono text-note" },
    /** Its minimum height: a few lines, `tall` (half the window, at most 460 px), or `fill` (an editor's: grown by its
     *  grip; on a phone-shaped window the room left in its flex column, never under `tall`'s, with no grip). */
    size: {
      default: "min-h-16",
      tall: TALL,
      fill: [TALL, "resize-y phone:flex-1 phone:resize-none"],
    },
    /** Lines wrapped, or kept whole and scrolled across (`whole`: an editor's code; wrapped on a phone-shaped window).
     *  Under a finger the text is 16 px, since iOS zooms into anything smaller. */
    lines: {
      wrap: "",
      whole: "whitespace-pre pointer-coarse:text-field phone:wrap-anywhere phone:whitespace-pre-wrap",
    },
  },
  defaultVariants: { variant: "text", size: "default", lines: "wrap" },
});

function Textarea({
  className,
  variant,
  size,
  lines,
  ...props
}: ComponentProps<"textarea"> & VariantProps<typeof textareaVariants>) {
  return (
    <textarea data-slot="textarea" className={cn(textareaVariants({ variant, size, lines }), className)} {...props} />
  );
}

const labelVariants = cva("flex items-center gap-2 select-none peer-disabled:opacity-(--opacity-disabled)", {
  variants: {
    /** The text's weight, or the emphasis' (450). */
    weight: { normal: "font-normal", medium: "font-medium" },
    /** A field's label in the secondary words' colour; an option's own words (a check's, a switch's) in the text's. */
    tone: { muted: "text-muted-foreground", foreground: "text-foreground" },
    /** The body's size, or the note's: a sub-label over its own control inside a row. */
    size: { body: "text-body", note: "text-note" },
    /** Dimmed with a control that cannot change, where the control is not its sibling (a box beside a label and a
     *  line under it). */
    dim: { false: "", true: "opacity-(--opacity-disabled)" },
  },
  defaultVariants: { weight: "normal", tone: "muted", size: "body", dim: false },
});

function Label({
  className,
  weight,
  tone,
  size,
  dim,
  ...props
}: ComponentProps<typeof LabelPrimitive.Root> & VariantProps<typeof labelVariants>) {
  return (
    <LabelPrimitive.Root
      data-slot="label"
      className={cn(labelVariants({ weight, tone, size, dim }), className)}
      {...props}
    />
  );
}

const kbdVariants = cva("inline-flex items-center justify-center whitespace-nowrap select-none", {
  variants: {
    /** A shortcut's key in words (`default`), a phone's key cap (`key`: its legend in the code face, pressed while
     *  `data-down` is on it), or a key's name laid over a picture (`tag`: it fills the box that its place gives it). */
    variant: {
      default:
        "h-badge w-fit min-w-(--spacing-badge) gap-1 rounded-sm border border-border bg-muted px-1.5 font-sans text-micro font-control text-muted-foreground",
      key: "h-6 min-w-6 rounded-md border border-b-2 border-border bg-card px-1.5 font-mono text-note font-control text-foreground tabular-nums transition-[background-color,border-color,color,translate] duration-75 data-[down]:translate-y-px data-[down]:border-selected-border data-[down]:border-b-selected-border data-[down]:bg-primary-tint data-[down]:text-foreground",
      tag: "size-full rounded-sm border border-border bg-popover font-mono text-micro font-control text-popover-foreground",
    },
  },
  defaultVariants: { variant: "default" },
});

function Kbd({ className, variant, ...props }: ComponentProps<"kbd"> & VariantProps<typeof kbdVariants>) {
  return <kbd data-slot="kbd" className={cn(kbdVariants({ variant }), className)} {...props} />;
}

const separatorVariants = cva(
  "shrink-0 bg-border data-[orientation=horizontal]:h-px data-[orientation=horizontal]:w-full data-[orientation=vertical]:w-px",
  {
    variants: {
      /** As long as its box, or short: a bar's divider between two groups (20 px). */
      length: { full: "data-[orientation=vertical]:h-full", short: "data-[orientation=vertical]:h-5" },
    },
    defaultVariants: { length: "full" },
  },
);

function Separator({
  className,
  orientation = "horizontal",
  decorative = true,
  length,
  ...props
}: ComponentProps<typeof SeparatorPrimitive.Root> & VariantProps<typeof separatorVariants>) {
  return (
    <SeparatorPrimitive.Root
      data-slot="separator"
      decorative={decorative}
      orientation={orientation}
      className={cn(separatorVariants({ length }), className)}
      {...props}
    />
  );
}

/** A progress bar on the tint, filled in the hue; `edge`, a 2 px line along a row's or a box's foot (the caller places
 *  it there), square-ended. */
function Progress({
  className,
  value,
  edge = false,
  ...props
}: ComponentProps<typeof ProgressPrimitive.Root> & { edge?: boolean }) {
  return (
    <ProgressPrimitive.Root
      data-slot="progress"
      data-edge={edge ? "" : undefined}
      value={value}
      className={cn("relative w-full overflow-hidden bg-tint", edge ? "h-0.5" : "h-1.5 rounded-full", className)}
      {...props}
    >
      <ProgressPrimitive.Indicator
        data-slot="progress-indicator"
        className={cn("h-full w-full flex-1 bg-primary transition-transform", !edge && "rounded-full")}
        style={{ transform: `translateX(-${100 - Math.min(100, Math.max(0, value ?? 0))}%)` }}
      />
    </ProgressPrimitive.Root>
  );
}

const spinnerVariants = cva("animate-spin", {
  variants: {
    /** A control's icon's size, or a line's (14 px: beside a note), or a body's (16 px). */
    size: { default: "size-icon-sm", note: "size-3.5", body: "size-4" },
  },
  defaultVariants: { size: "default" },
});

/** A turning ring; decorative (the words beside it say what is going on). */
function Spinner({ className, size, ...props }: ComponentProps<"svg"> & VariantProps<typeof spinnerVariants>) {
  return <Loader2Icon aria-hidden="true" className={cn(spinnerVariants({ size }), className)} {...props} />;
}

const skeletonVariants = cva("animate-pulse bg-muted", {
  variants: {
    /** A control's corner, or a card's (a card that is still on its way). */
    corner: { control: "rounded-md", card: "rounded-lg" },
  },
  defaultVariants: { corner: "control" },
});

/** Where something is on its way: its own size is the page's (its width and height are layout). */
function Skeleton({ className, corner, ...props }: ComponentProps<"div"> & VariantProps<typeof skeletonVariants>) {
  return <div data-slot="skeleton" className={cn(skeletonVariants({ corner }), className)} {...props} />;
}

const calloutVariants = cva(
  "flex items-start gap-2 rounded-lg border px-3 py-2.5 text-body text-foreground [&>svg]:mt-[calc((var(--text-body--line-height)-var(--spacing-icon-sm))/2)] [&>svg]:size-icon-sm [&>svg]:shrink-0",
  {
    variants: {
      variant: {
        info: "border-border bg-tint [&>svg]:text-muted-foreground",
        destructive: "border-destructive-edge bg-destructive-tint [&>svg]:text-destructive",
        warning: "border-warning-edge bg-warning-tint [&>svg]:text-warning",
        primary: "border-primary-edge bg-primary-tint [&>svg]:text-primary",
      },
    },
    defaultVariants: { variant: "info" },
  },
);

/** Each variant's icon, drawn before the words unless the callout names its own (`icon`) or none (`icon={false}`). */
const CALLOUT_ICONS = {
  info: InfoIcon,
  destructive: OctagonAlertIcon,
  warning: TriangleAlertIcon,
  primary: InfoIcon,
} as const;

/** A problem or a fact said where it is: the variant tints the edge, the ground and the icon; the words stay the
 *  text's. */
function Callout({
  className,
  variant,
  icon,
  children,
  ...props
}: ComponentProps<"div"> & VariantProps<typeof calloutVariants> & { icon?: ReactNode }) {
  const Icon = CALLOUT_ICONS[variant ?? "info"];
  return (
    <div data-slot="callout" className={cn(calloutVariants({ variant }), className)} {...props}>
      {icon === undefined || icon === true ? <Icon aria-hidden="true" /> : icon === false ? null : icon}
      {children}
    </div>
  );
}

export { Callout, Input, Kbd, Label, Progress, Separator, Skeleton, Spinner, Textarea, calloutVariants, labelVariants };
