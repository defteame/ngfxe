// SPDX-License-Identifier: MPL-2.0
// A filter in force: its words, and the button that removes it.

import { XIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { RowIconButton } from "@ngfxe/ui-kit/components/list";

export function FilterChip({
  children,
  remove,
  onRemove,
  title,
  ...data
}: {
  children: ReactNode;
  /** The remove button's name ("Remove Family: UPP"). */
  remove: string;
  onRemove: () => void;
  /** The chip's words in full, where they are cut. */
  title?: string;
} & Record<`data-${string}`, string>): ReactNode {
  return (
    <span className="inline-flex max-w-full min-w-0 items-center" {...data}>
      <Badge
        variant="outline"
        className="max-w-full min-w-0"
        title={title ?? (typeof children === "string" ? children : undefined)}
      >
        <span className="truncate">{children}</span>
      </Badge>
      <RowIconButton label={remove} onClick={onRemove}>
        <XIcon aria-hidden="true" />
      </RowIconButton>
    </span>
  );
}
