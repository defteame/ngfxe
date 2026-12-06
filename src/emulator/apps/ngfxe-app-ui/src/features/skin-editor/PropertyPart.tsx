// SPDX-License-Identifier: MPL-2.0
// A part of the properties (`./Properties.tsx`, `./PointFields.tsx`, `./PackageDetails.tsx`): headed by a section
// label, a hairline between one and the next.

import type { ReactNode } from "react";

import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";

/** A part of the properties: its section label (`title`; `level` its heading's), its fields under it, a
 *  hairline above it where a part stands before it. */
export function Part({
  title,
  level = "h3",
  data,
  children,
}: {
  title: string;
  level?: "h3" | "h4";
  data?: Readonly<Record<`data-${string}`, string>>;
  children: ReactNode;
}) {
  const H = level;
  return (
    <div className="flex flex-col gap-2 not-first:border-t not-first:border-border not-first:pt-4" {...data}>
      <SectionLabel asChild>
        <H>{title}</H>
      </SectionLabel>
      {children}
    </div>
  );
}
