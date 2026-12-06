// SPDX-License-Identifier: MPL-2.0
// A group of a place's or a size's fields under a label of a field's size (a view's frame, a point's handle, the
// mirror's axis): its fields carry their letters inside them (X, Y, W, H), so no label stands over each.

import type { ReactNode } from "react";

import { labelVariants } from "@ngfxe/ui-kit/components/form";

/** A place's or a size's fields under a label of the field's size (a view's frame, the mirror's axis). */
export function FieldGroup({ legend, children }: { legend: string; children: ReactNode }) {
  return (
    <fieldset className="flex min-w-0 flex-col gap-1.5">
      <legend className={labelVariants()}>{legend}</legend>
      {children}
    </fieldset>
  );
}
