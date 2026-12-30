// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Button (MIT, new-york-v4), adapted:
//
// - Sizes are tokens: `sm`, `default`, `lg` (the three control heights); `icon`, `icon-sm` (square at the control's and
//   the small control's height); `bar`, `icon-bar` (a bar's control beside its meters, the `Meter`'s box).
// - One state model: hover a fill, pressed a stronger one (set on pointerdown, so a tap shows at once); disabled dimmed
//   with the pointer kept, so its reason still shows; one focus ring. `destructive-soft` is the destructive colour on
//   its own tint; `destructive-ghost` the colour alone, the ghost's steps under the pointer and while held (a quiet
//   Stop); `primary-ghost` the same in the accent colour, for a ghost that is to be found now.
// - The secondary button is the quiet tint with no line (`--tint`, the same step on every surface); `outline` is its
//   other name, the same button. A ghost or secondary toggle that is on (`aria-pressed`) takes the selection's tint and
//   line, the one line a button draws (a state's), but in a bar the pressed step alone; a link to the page shown (`aria-current="page"`) a neutral fill and no
//   line (`--nav-current`); a menu's trigger keeps its hover fill while its menu is open.
// - `pull` draws a ghost back by its padding so its words (an ×'s strokes) line up with the text beside it; `flush`
//   keeps a line of text its height round a button in it; `split` joins two into one, an action and the chevron of its
//   other choices; `loading` shows a spinner in the icon's place.
// - Its hit area reaches 44 px where a finger can touch. The cursor stays an arrow: the hand is for links alone.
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

import { Slot } from "@radix-ui/react-slot";
import { cva, type VariantProps } from "class-variance-authority";
import { Loader2Icon } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

/** A bar's item (the meter's box): a step under the small control's height, at least a target wide, its hit area a
 *  target's height. */
const BAR_ITEM =
  "h-[calc(var(--spacing-control-sm)-0.25rem)] min-w-target focus-visible:outline-offset-(--focus-offset-inset) after:inset-x-0 after:-inset-y-[calc((var(--spacing-target)-var(--spacing-control-sm)+0.25rem)/2)] [&_svg:not([class*='size-'])]:size-icon-xs";

/** A fill in the ring's own hue (the primary button, the destructive one) and a link's words: the ring apart from them,
 *  the ground between, since on their edge it would melt into them. */
const APART = "focus-visible:outline-offset-(--focus-offset-apart) demo-focus:outline-offset-(--focus-offset-apart)";

/** The secondary button (`outline` too): the quiet tint and no line, a step stronger under the pointer and while held;
 *  on (`aria-pressed`), the selection's tint and its line; a link to the page shown, the neutral fill. */
const SECONDARY = [
  "bg-secondary text-secondary-foreground not-disabled:hover:bg-tint-hover not-disabled:pressed:bg-tint-pressed demo-hover:bg-tint-hover",
  "data-popup-open:bg-tint-hover data-[state=open]:bg-tint-hover aria-[haspopup=menu]:aria-expanded:bg-tint-hover",
  "aria-pressed:bg-selected aria-pressed:text-foreground aria-pressed:shadow-[inset_0_0_0_1px_var(--selected-border)]",
  "aria-[current=page]:bg-nav-current aria-[current=page]:text-foreground",
  // on, it stays on under the pointer and while held: the selection's tint, the steps laid over it
  "aria-pressed:not-disabled:hover:bg-selected aria-pressed:not-disabled:hover:overlay-hover aria-pressed:not-disabled:pressed:bg-selected aria-pressed:not-disabled:pressed:overlay-pressed",
  "aria-[current=page]:not-disabled:hover:bg-nav-current aria-[current=page]:not-disabled:hover:overlay-hover",
];

/** A filled action that cannot act: the quiet tint and the secondary words at full strength (4.5:1), where the hue
 *  dimmed by half would leave its words under 3:1 on its own fill; its reason in sight beside it. */
const FILLED_OFF = [
  "disabled:bg-tint disabled:text-muted-foreground disabled:opacity-100",
  "aria-disabled:bg-tint aria-disabled:text-muted-foreground aria-disabled:opacity-100 aria-disabled:hover:bg-tint aria-disabled:pressed:bg-tint",
];

const buttonVariants = cva(
  [
    interactive({ hit: true }),
    "inline-flex shrink-0 items-center justify-center gap-2 rounded-md text-body font-control whitespace-nowrap transition-[color,background-color,border-color] duration-(--dur-fast) select-none aria-disabled:opacity-(--opacity-disabled)",
  ],
  {
    variants: {
      variant: {
        default: [
          APART,
          "bg-primary font-strong text-primary-foreground not-disabled:hover:bg-primary-hover not-disabled:pressed:bg-primary-pressed demo-hover:bg-primary-hover",
          FILLED_OFF,
        ],
        destructive: [
          APART,
          "bg-destructive text-destructive-foreground not-disabled:hover:bg-destructive-hover not-disabled:pressed:bg-destructive-pressed demo-hover:bg-destructive-hover",
          FILLED_OFF,
        ],
        // under the pointer and while held its words a step toward the text's colour, at 4.5:1 on the tint
        "destructive-soft": [
          "bg-destructive-tint text-destructive not-disabled:hover:bg-destructive-tint-hover not-disabled:pressed:bg-destructive-tint-pressed demo-hover:bg-destructive-tint-hover",
          "not-disabled:hover:text-destructive-text-hover not-disabled:pressed:text-destructive-text-hover demo-hover:text-destructive-text-hover",
        ],
        "destructive-ghost": [
          // the ghost's steps laid over its ground (its colour is its words'), in the one band
          "text-destructive not-disabled:hover:overlay-hover not-disabled:pressed:overlay-pressed demo-hover:overlay-hover",
          "not-disabled:pressed:text-destructive-text-hover",
        ],
        "primary-ghost":
          "text-primary not-disabled:hover:overlay-hover not-disabled:pressed:overlay-pressed demo-hover:overlay-hover",
        outline: SECONDARY,
        secondary: SECONDARY,
        ghost: [
          "not-disabled:hover:overlay-hover not-disabled:hover:text-hover-foreground not-disabled:pressed:overlay-pressed demo-hover:overlay-hover demo-hover:text-hover-foreground",
          "aria-[haspopup=menu]:aria-expanded:bg-hover data-popup-open:bg-hover data-[state=open]:bg-hover",
          "aria-pressed:bg-selected aria-pressed:text-foreground aria-pressed:shadow-[inset_0_0_0_1px_var(--selected-border)]",
          // a link to the page shown (`aria-current="page"`): navigation, so no hue and no line
          "aria-[current=page]:bg-nav-current aria-[current=page]:text-foreground",
        ],
        link: [
          APART,
          "text-foreground underline decoration-underline underline-offset-4 not-disabled:hover:decoration-foreground not-disabled:pressed:decoration-foreground demo-hover:decoration-foreground",
        ],
      },
      size: {
        default: "h-control px-4 has-[>svg]:px-3",
        lg: "h-control-lg px-5 has-[>svg]:px-4",
        sm: "h-control-sm gap-1.5 px-3 has-[>svg]:px-2.5",
        /* the small one nearer to its neighbours, as a menu title's `tight`: titles in a bar with little room */
        "tight-sm": "h-control-sm gap-1.5 px-2 has-[>svg]:px-1.5",
        xs: "h-control-sm gap-1 px-2 text-note has-[>svg]:px-1.5 [&_svg:not([class*='size-'])]:size-icon-xs",
        icon: "size-control",
        "icon-sm": "size-control-sm",
        "icon-xs": "size-control-sm [&_svg:not([class*='size-'])]:size-icon-xs",
        /* inline in a line of notes: no height or padding of its own (a link's) */
        inline: "h-auto gap-1 px-0 text-note has-[>svg]:px-1.5 [&_svg:not([class*='size-'])]:size-icon-xs",
        /* a status bar's control beside its meters: the meter's height, words, icons, target and hit area; its focus
           ring inside, since the bar's edge clips what stands outside */
        bar: [
          BAR_ITEM,
          "gap-1.5 px-2 text-note has-[>svg]:px-1.5 aria-[haspopup=menu]:aria-expanded:bg-hover data-popup-open:bg-hover data-[state=open]:bg-hover",
          // pressed and not yet done, it looks as it does while it is held: nothing in a bar is filled with a hue
          "aria-pressed:bg-transparent aria-pressed:overlay-pressed aria-pressed:shadow-none",
        ],
        "icon-bar": [BAR_ITEM, "px-0"],
        /* a row of actions' small button whose words may take two lines (its height grows with them) */
        "wrap-sm": "h-auto min-h-control-sm gap-1.5 px-3 py-1.5 whitespace-normal has-[>svg]:px-2.5",
      },
      /** Drawn back by its padding at its start or its end, so its words (its icon) line up with the text column;
       *  `mark`, at its end by the strokes of its ×, which stop short of the icon's box. */
      pull: { none: "", start: "", end: "", mark: "" },
      /** Its height kept out of a line of text it stands in: the line stays its own height. */
      flush: { false: "", true: "" },
      /** One of two buttons that look like one: its `action`, or at its end the chevron that opens its other choices
       *  (`menu`): a target wide behind a hairline, its hover fill kept while the popover after it is open. */
      split: {
        none: "",
        action: "rounded-r-none focus-visible:z-(--z-raised)",
        menu: [
          "w-target rounded-l-none border-l border-edge focus-visible:z-(--z-raised)",
          "[&:has(+:popover-open)]:bg-tint-hover",
        ],
      },
    },
    compoundVariants: [
      { pull: "start", size: "default", className: "-ml-4 has-[>svg]:-ml-3" },
      { pull: "start", size: "lg", className: "-ml-5 has-[>svg]:-ml-4" },
      { pull: "start", size: ["sm", "wrap-sm"], className: "-ml-3 has-[>svg]:-ml-2.5" },
      { pull: "start", size: ["tight-sm", "xs", "bar"], className: "-ml-2 has-[>svg]:-ml-1.5" },
      { pull: "start", size: "icon", className: "-ml-[calc((var(--spacing-control)-var(--spacing-icon-sm))/2)]" },
      { pull: "start", size: "icon-sm", className: "-ml-[calc((var(--spacing-control-sm)-var(--spacing-icon-sm))/2)]" },
      { pull: "start", size: "icon-xs", className: "-ml-[calc((var(--spacing-control-sm)-var(--spacing-icon-xs))/2)]" },
      { pull: "end", size: "default", className: "-mr-4 has-[>svg]:-mr-3" },
      { pull: "end", size: "lg", className: "-mr-5 has-[>svg]:-mr-4" },
      { pull: "end", size: ["sm", "wrap-sm"], className: "-mr-3 has-[>svg]:-mr-2.5" },
      { pull: "end", size: ["tight-sm", "xs", "bar"], className: "-mr-2 has-[>svg]:-mr-1.5" },
      { pull: "end", size: "icon", className: "-mr-[calc((var(--spacing-control)-var(--spacing-icon-sm))/2)]" },
      { pull: "end", size: "icon-sm", className: "-mr-[calc((var(--spacing-control-sm)-var(--spacing-icon-sm))/2)]" },
      { pull: "end", size: "icon-xs", className: "-mr-[calc((var(--spacing-control-sm)-var(--spacing-icon-xs))/2)]" },
      {
        pull: "mark",
        size: "icon-xs",
        className: "-mr-[calc((var(--spacing-control-sm)-var(--spacing-icon-xs))/2+var(--spacing-icon-xs)*5/24)]",
      },
      {
        flush: true,
        size: ["default", "icon"],
        className: "-my-[calc((var(--spacing-control)-var(--text-body--line-height))/2)]",
      },
      {
        flush: true,
        size: ["sm", "tight-sm", "xs", "icon-sm", "icon-xs"],
        className: "-my-[calc((var(--spacing-control-sm)-var(--text-body--line-height))/2)]",
      },
      {
        flush: true,
        size: "lg",
        className: "-my-[calc((var(--spacing-control-lg)-var(--text-body--line-height))/2)]",
      },
    ],
    defaultVariants: {
      variant: "default",
      size: "default",
      pull: "none",
      flush: false,
      split: "none",
    },
  },
);

/** A button whose words may take two lines (a row of actions): a control's height with one line, taller with two (its
 *  padding is the control's height less one line). */
const WRAP =
  "h-auto min-h-control justify-start text-left whitespace-normal py-[calc((var(--spacing-control)-var(--text-body--line-height))/2-1px)]";

type ButtonProps = ComponentProps<"button"> &
  VariantProps<typeof buttonVariants> & {
    asChild?: boolean;
    /** Working: a spinner in the leading icon's place, `aria-busy`; the button keeps its colour (not dimmed). */
    loading?: boolean;
    /** Words that may take two lines (`WRAP`): a row of actions. */
    wrap?: boolean;
  };

function Button({
  className,
  variant = "default",
  size = "default",
  pull = "none",
  flush = false,
  split = "none",
  asChild = false,
  loading = false,
  wrap = false,
  children,
  ...props
}: ButtonProps) {
  const Comp = asChild ? Slot : "button";
  return (
    <Comp
      data-slot="button"
      data-variant={variant}
      data-size={size}
      data-loading={loading ? "" : undefined}
      aria-busy={loading ? true : undefined}
      className={cn(
        buttonVariants({ variant, size, pull, flush, split }),
        wrap && WRAP,
        loading && "[&>svg:not([data-spinner])]:hidden",
        className,
      )}
      {...(asChild ? {} : { type: "button" as const })}
      {...props}
    >
      {/* as its child (a link), the child alone: the slot takes one element */}
      {asChild ? (
        children
      ) : (
        <>
          {loading ? <Loader2Icon data-spinner="" aria-hidden="true" className="animate-spin" /> : null}
          {children}
        </>
      )}
    </Comp>
  );
}

export { Button, buttonVariants };
