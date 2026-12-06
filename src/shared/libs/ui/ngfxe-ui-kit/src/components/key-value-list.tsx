// SPDX-License-Identifier: MPL-2.0
// Facts as names and values (`<dl>`): names muted, values in the text colour with tabular figures, the code face for a
// literal (`mono`: a file name, an id). Names in a column as wide as the widest; under a 32 rem container, where a
// form stacks (`./form-row.tsx`), each name over its value, as a field's label over its control, so facts beside a
// form or a panel's status read in its one rhythm. `layout="form"` lines the values up with a two-column settings
// form's controls; lists in one
// `KeyValueGrid` (`layout="shared"`) share one name column. A value of key caps (`caps`) wraps them, its name centred
// on their first line; `split` draws a hairline above a pair that starts a group.

import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";

const listVariants = cva("grid min-w-0 gap-x-4 gap-y-1.5 text-body @max-lg:grid-cols-1 @max-lg:gap-y-3", {
  variants: {
    layout: {
      default: "grid-cols-[max-content_minmax(0,1fr)]",
      form: "grid-cols-[max-content_minmax(0,1fr)] @lg:grid-cols-[var(--spacing-form-label)_minmax(0,1fr)] @lg:gap-x-(--spacing-form-gap)",
      shared: "col-span-full grid-cols-subgrid",
    },
  },
  defaultVariants: { layout: "default" },
});

function KeyValueList({ className, layout, ...props }: ComponentProps<"dl"> & VariantProps<typeof listVariants>) {
  return (
    <dl
      data-slot="key-value-list"
      data-layout={layout ?? "default"}
      className={cn(listVariants({ layout }), className)}
      {...props}
    />
  );
}

/** A name and its value. */
function KeyValue({
  label,
  mono = false,
  caps = false,
  split = false,
  className,
  children,
  ...props
}: Omit<ComponentProps<"div">, "children"> & {
  label: ReactNode;
  mono?: boolean;
  caps?: boolean;
  split?: boolean;
  children: ReactNode;
}) {
  return (
    <div
      data-slot="key-value"
      className={cn(
        "col-span-full grid min-w-0 grid-cols-subgrid @max-lg:gap-y-0.5",
        caps ? "items-start" : "items-baseline",
        split && "mt-1 border-t pt-2",
        className,
      )}
      {...props}
    >
      <dt className={cn("text-muted-foreground", caps && "py-[calc((1.5rem-var(--text-body--line-height))/2)]")}>
        {label}
      </dt>
      <dd className={cn("min-w-0 text-foreground tabular-nums", mono && "font-mono", caps && "flex flex-wrap gap-1")}>
        {children}
      </dd>
    </div>
  );
}

/** Lists that share one name column (each `layout="shared"`), and what stands between them (a section's head). */
function KeyValueGrid({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="key-value-grid"
      className={cn(
        "grid min-w-0 grid-cols-[max-content_minmax(0,1fr)] gap-x-4 *:col-span-full @max-lg:grid-cols-1",
        className,
      )}
      {...props}
    />
  );
}

export { KeyValue, KeyValueGrid, KeyValueList };
