// SPDX-License-Identifier: MPL-2.0
// A group of developer-only controls in the Developer section, shown while the developer options are
// (`./DeveloperSwitch.tsx`).

import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { useId, type ReactNode } from "react";

import { useDeveloper } from "./useDeveloper";

/** A group of developer-only controls, named for what it sets, its actions in its head, flat on the well like the
 *  menu's groups; nothing while the options are off. */
export function DeveloperGroup({
  title,
  actions,
  children,
}: {
  title: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  const on = useDeveloper();
  const id = useId();
  if (!on) return null;
  return (
    <section className="flex flex-col gap-1" aria-labelledby={id} data-developer-group="">
      <SectionHead titleId={id} actions={actions}>
        {title}
      </SectionHead>
      {children}
    </section>
  );
}
