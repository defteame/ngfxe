// SPDX-License-Identifier: MPL-2.0
// A group of a section's controls, flat on the well: its head (the kit's `SectionHead`, a small control tall, its own
// actions at its end) and its content 4 px below. Groups stand 20 px apart (`gap-5`).

import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { useId, type ReactNode } from "react";

export function Group({
  title,
  actions,
  children,
  name,
}: {
  title: string;
  actions?: ReactNode;
  children: ReactNode;
  name?: string;
}) {
  const id = useId();
  return (
    <section className="flex flex-col gap-1" aria-labelledby={id} data-menu-group={name}>
      <SectionHead titleId={id} actions={actions}>
        {title}
      </SectionHead>
      {children}
    </section>
  );
}
