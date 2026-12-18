// SPDX-License-Identifier: MPL-2.0 AND MIT
// shadcn/ui's Badge (MIT, new-york-v4): the badge token's height with the micro words, or a row's (`size="note"`: the
// note's words, beside a row's second line); tinted, no outline, small corners (`rounded-sm`); tones for an exception
// (success, warning, destructive), the primary, a quiet one and a live source's.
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

import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";

import { cn } from "../utils";

const badgeVariants = cva(
  "inline-flex w-fit shrink-0 items-center justify-center gap-1 overflow-hidden rounded-sm border border-transparent px-1.5 font-sans font-control whitespace-nowrap [&>svg]:pointer-events-none [&>svg]:size-icon-xs",
  {
    variants: {
      variant: {
        default: "bg-primary-tint text-primary",
        secondary: "bg-secondary text-secondary-foreground",
        destructive: "bg-destructive-tint text-destructive",
        success: "bg-success-tint text-success",
        warning: "bg-warning-tint text-warning",
        outline: "bg-muted text-muted-foreground",
        /* the live pill's: a source on the air (a camera, a microphone) */
        live: "bg-live text-live-foreground",
        /* a count riding on a control (notices held): the primary, solid */
        solid: "bg-primary text-primary-foreground",
      },
      /** A line of its own tone round it (a kind among kinds, each told apart by its edge too). */
      edge: { false: "", true: "" },
      /** No padding of its own: what it holds pads itself (a button that is the whole badge). */
      bare: { false: "", true: "px-0" },
      size: {
        default: "h-badge text-micro",
        /* a row's: beside the note's words */
        note: "h-5 text-note",
        /* a count's: a round mark 16 px high, its figures tabular */
        count: "h-4 min-w-4 rounded-full px-1 text-micro tabular-nums",
      },
    },
    compoundVariants: [
      { edge: true, variant: "default", className: "border-primary-edge" },
      { edge: true, variant: "destructive", className: "border-destructive-edge" },
      { edge: true, variant: "success", className: "border-success-edge" },
      { edge: true, variant: "warning", className: "border-warning-edge" },
      { edge: true, variant: "outline", className: "border-border" },
    ],
    defaultVariants: {
      variant: "default",
      size: "default",
      edge: false,
      bare: false,
    },
  },
);

function Badge({
  className,
  variant = "default",
  size = "default",
  edge = false,
  bare = false,
  ...props
}: ComponentProps<"span"> & VariantProps<typeof badgeVariants>) {
  return (
    <span
      data-slot="badge"
      data-variant={variant}
      className={cn(badgeVariants({ variant, size, edge, bare }), className)}
      {...props}
    />
  );
}

/** What a badge lies on where its row has a fill of its own (a tree's chosen row): the page's ground, so that its words
 *  keep their contrast on its tint. */
const badgeGround = "flex shrink-0 rounded-sm bg-background";

export { Badge, badgeGround, badgeVariants };
