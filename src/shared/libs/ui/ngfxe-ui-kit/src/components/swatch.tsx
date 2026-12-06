// SPDX-License-Identifier: MPL-2.0
// A colour's mark (a look's, a field's value): a dot in that colour with one ring inside it, the words' colour at 40 %,
// so it shows on any ground in either mode whatever the colour. Its size: a line's (10 px), a row's (12 px), or a
// field's (20 px, its corners a badge's, beside the field that sets it).

import type { ComponentProps } from "react";

import { cn } from "../utils";

const SIZE = {
  line: "size-2.5 rounded-full",
  row: "size-3 rounded-full",
  field: "size-5 rounded-sm",
} as const;

function Swatch({
  colour,
  size = "row",
  className,
  ...props
}: Omit<ComponentProps<"span">, "style" | "children"> & { colour: string | undefined; size?: keyof typeof SIZE }) {
  return (
    <span
      aria-hidden="true"
      data-slot="swatch"
      className={cn("shrink-0 ring-1 ring-faint-foreground ring-inset", SIZE[size], className)}
      style={{ backgroundColor: colour }}
      {...props}
    />
  );
}

export { Swatch };
