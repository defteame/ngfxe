// SPDX-License-Identifier: MPL-2.0
// A card of Home's notes that its button closes for good (`./VoteCard.tsx`, `./SpeedCard.tsx`): the privacy notice's
// kind, a rounded border on the card's ground, an icon before the words, the × after them, both centred on the first
// line and not making it taller.

import { XIcon, type LucideIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

export function HomeCard({
  head,
  icon: Icon,
  close,
  onClose,
  children,
  ...data
}: {
  /** The id of the words that name the card. */
  head: string;
  icon: LucideIcon;
  /** The name of its ×, its own among those of the page. */
  close: string;
  onClose: () => void;
  children: ReactNode;
} & Omit<ComponentProps<"section">, "children" | "className">) {
  return (
    <section
      {...data}
      aria-labelledby={head}
      className="flex items-start gap-2.5 rounded-lg border bg-card px-4 py-2.5"
    >
      <span className="flex h-(--text-body--line-height) shrink-0 items-center" aria-hidden="true">
        <Icon className="size-icon-sm text-muted-foreground" />
      </span>
      <p className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3 gap-y-1 text-left text-body text-muted-foreground">
        {children}
      </p>
      <span className="flex h-(--text-body--line-height) shrink-0 items-center">
        <Button variant="ghost" size="icon-xs" pull="mark" aria-label={close} onClick={onClose}>
          <XIcon />
        </Button>
      </span>
    </section>
  );
}
