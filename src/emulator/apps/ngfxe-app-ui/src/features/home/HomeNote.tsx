// SPDX-License-Identifier: MPL-2.0
// One of Home's notes at its head: a quiet card with what happened, what can be done about it (`./HomeNoteButton.tsx`),
// and its ×, whose name says what it closes: several notes may stand on the page.

import { InfoIcon, XIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

export function HomeNote({
  children,
  action,
  close,
  onClose,
  ...props
}: Omit<ComponentProps<"div">, "className" | "role"> & {
  action?: ReactNode;
  /** The name of its ×. */
  close: string;
  onClose: () => void;
}) {
  return (
    <div
      className="flex items-start gap-x-2.5 gap-y-2 rounded-lg border bg-card px-4 py-2.5 text-body @max-[40rem]/page:flex-wrap @[40rem]/page:items-center"
      role="status"
      {...props}
    >
      <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
        <InfoIcon className="size-icon-sm text-muted-foreground" />
      </span>
      <span className="min-w-0 flex-1 text-pretty text-foreground" data-words="">
        {children}
      </span>
      {action}
      {/* centred on the first line, not making it taller, as the next card's is */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center">
        <Button variant="ghost" size="icon-xs" pull="mark" aria-label={close} onClick={onClose}>
          <XIcon />
        </Button>
      </span>
    </div>
  );
}
