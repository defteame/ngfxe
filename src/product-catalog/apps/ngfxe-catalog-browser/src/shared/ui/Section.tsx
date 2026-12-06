// SPDX-License-Identifier: MPL-2.0
// A section of a reading page: the kit's section head (its label and its actions), a note under it, then its body, flat
// on the page.

import { type ReactNode, useId } from "react";

import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { cn } from "@ngfxe/ui-kit/utils";

export function Section({
  title,
  note,
  actions,
  children,
  className,
  id,
  ...data
}: {
  title: ReactNode;
  /** What the section holds, where its title does not say. */
  note?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
  id?: string;
} & Record<`data-${string}`, string | undefined>): ReactNode {
  const titleId = useId();
  return (
    <section id={id} aria-labelledby={titleId} className={cn("flex min-w-0 flex-col gap-1", className)} {...data}>
      <SectionHead titleId={titleId} actions={actions}>
        {title}
      </SectionHead>
      {note !== undefined ? <p className="text-note text-muted-foreground">{note}</p> : null}
      <div className="mt-1 min-w-0">{children}</div>
    </section>
  );
}
