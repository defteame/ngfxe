// SPDX-License-Identifier: MPL-2.0
// A part a person opens to read more: the platform's `<details>` (its keys, find-in-page, its state in the markup), its
// summary a row with a chevron that turns as it opens. Three looks: `note` (secondary words on a quiet well), `box`
// (the content under a hairline), or `plain` (a line under a control: muted chevron and words, no box, the content
// indented to its words, the summary's hit area a text link's).

import { cva, type VariantProps } from "class-variance-authority";
import { ChevronRightIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";
import { interactive } from "./interactive";

const collapsibleVariants = cva("group", {
  variants: {
    variant: {
      note: "rounded-lg border bg-tint text-note text-muted-foreground",
      box: "rounded-lg border bg-tint text-body",
      // what it holds starts under the summary's words: the chevron's width and the gap
      plain: "text-body [&>:not(summary)]:ml-[calc(var(--spacing-icon-xs)+0.375rem)]",
    },
  },
  defaultVariants: { variant: "box" },
});

/** The summary's steps lie over the box's own tint, as an item's over a track (`--track-hover`, then `--pressed`),
 *  never the tint's own steps on top of it, which would stack past the band; a note's words step to the text's colour. */
const SUMMARY = {
  note: cn(
    interactive({ focus: "inside", icon: "none", dim: false }),
    "flex min-h-target list-none items-center gap-1.5 rounded-lg px-3 py-2 font-normal select-none hover:bg-track-hover hover:text-foreground pressed:bg-pressed pressed:text-foreground demo-hover:bg-track-hover demo-hover:text-foreground [&::-webkit-details-marker]:hidden",
  ),
  box: cn(
    interactive({ focus: "inside", icon: "none", dim: false }),
    "flex min-h-target cursor-pointer list-none items-center gap-1.5 rounded-lg px-4 py-2.5 font-normal select-none hover:bg-track-hover pressed:bg-pressed demo-hover:bg-track-hover [&::-webkit-details-marker]:hidden",
  ),
  plain: cn(
    interactive({ focus: "apart", hit: "text", icon: "none" }),
    "flex w-fit list-none items-center gap-1.5 rounded-sm text-muted-foreground select-none hover:text-foreground pressed:text-foreground demo-hover:text-foreground [&::-webkit-details-marker]:hidden",
  ),
} as const;

const CHEVRON = {
  note: "size-3.5 shrink-0 transition-transform group-open:rotate-90",
  box: "size-4 shrink-0 transition-transform group-open:rotate-90",
  plain: "size-icon-xs shrink-0 transition-transform group-open:rotate-90",
} as const;

function Collapsible({
  summary,
  variant = "box",
  className,
  children,
  ...props
}: Omit<ComponentProps<"details">, "summary"> &
  VariantProps<typeof collapsibleVariants> & {
    /** The words that open it. */
    summary: ReactNode;
  }) {
  const v = variant ?? "box";
  return (
    <details
      data-slot="collapsible"
      data-variant={v}
      className={cn(collapsibleVariants({ variant: v }), className)}
      {...props}
    >
      <summary className={SUMMARY[v]}>
        <ChevronRightIcon aria-hidden="true" className={CHEVRON[v]} />
        {summary}
      </summary>
      {children}
    </details>
  );
}

export { Collapsible };
