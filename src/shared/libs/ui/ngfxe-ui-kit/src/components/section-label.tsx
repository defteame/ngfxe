// SPDX-License-Identifier: MPL-2.0
// A section's label, from the label tokens (`--font-label`, `--label-case`, `--tracking-label`, `--text-label`) in the
// secondary words' colour: the `section-label` utility in ../styles.css, which the menus' group headings use too. Its
// words are written in sentence case (the capitals are the theme's), so a screen reader reads words, not letters.
// There is more room above the label than under it; a note saying what the section holds may sit between.
//
// `SectionHead`: a section's label and its own actions at the end, one band a small control tall with or without them,
// so every label stands at the same distance from what is above and below it. The actions are ghost buttons
// (`size="sm"`, `icon-sm`), with no edge of their own over the box the section holds; the last is drawn back by its
// padding (`pull="end"`), so its words or icon end on that box's edge. Where the band is too narrow for both, the
// actions take a line of their own under the label, still at the end.

import { Slot } from "@radix-ui/react-slot";
import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";

/** A section's label: an `h3` unless `asChild` lends the look to the element inside (an `h2`, a caption, a field's
 *  `label`, a `span`). */
function SectionLabel({ asChild = false, className, ...props }: ComponentProps<"h3"> & { asChild?: boolean }) {
  const Comp = asChild ? Slot : "h3";
  return <Comp data-slot="section-label" className={cn("section-label", className)} {...props} />;
}

/** A section's head: its label (`level` its heading's, `titleId` its id) and its `actions`. */
function SectionHead({
  actions,
  level = "h3",
  titleId,
  className,
  children,
  ...props
}: ComponentProps<"div"> & {
  actions?: ReactNode;
  level?: "h2" | "h3" | "h4";
  titleId?: string | undefined;
}) {
  const H = level;
  return (
    <div
      data-slot="section-head"
      className={cn("flex min-h-control-sm min-w-0 items-center justify-between gap-2", className)}
      {...props}
    >
      <SectionLabel asChild>
        <H id={titleId} className="min-w-0">
          {children}
        </H>
      </SectionLabel>
      {actions ? (
        <div data-slot="section-head-actions" className="ml-auto flex shrink-0 items-center gap-1">
          {actions}
        </div>
      ) : null}
    </div>
  );
}

export { SectionHead, SectionLabel };
