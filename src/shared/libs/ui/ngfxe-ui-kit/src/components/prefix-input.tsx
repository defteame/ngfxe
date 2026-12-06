// SPDX-License-Identifier: MPL-2.0
// A field with a short muted word inside its box before what is typed (a coordinate's X, Y, W, H), so a row of such
// fields needs no labels. Its name is the field's own (`aria-label`, or a label's `htmlFor`), not the word.

import type { ComponentProps, ReactNode } from "react";

import { cn } from "../utils";
import { Input } from "./form";

function PrefixInput({
  prefix,
  className,
  ...props
}: Omit<ComponentProps<typeof Input>, "className" | "prefix"> & {
  /** The word before what is typed. */
  prefix: ReactNode;
  /** Its place in the layout (on the field's box). */
  className?: string;
}) {
  return (
    <div data-slot="prefix-input" className={cn("relative flex min-w-0 items-center", className)}>
      <span
        aria-hidden="true"
        data-slot="prefix-input-prefix"
        className="pointer-events-none absolute left-2.5 text-note text-muted-foreground"
      >
        {prefix}
      </span>
      <Input className="pl-7" {...props} />
    </div>
  );
}

export { PrefixInput };
