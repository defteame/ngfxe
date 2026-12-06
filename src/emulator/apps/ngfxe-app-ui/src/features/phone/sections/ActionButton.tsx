// SPDX-License-Identifier: MPL-2.0
// A section's action: the kit's `RowButton` (icon and words, no box, a quiet fill under the pointer) in the Actions and
// Snapshots sections' `Rows`; at its end a muted word for a state (Pause's *Paused*) or why it is off, or a chevron
// where it goes to another section.

import { type ReactNode } from "react";

import { RowButton } from "@ngfxe/ui-kit/components/list";

export function ActionButton({
  icon,
  children,
  onClick,
  disabled,
  title,
  aside,
  ...data
}: {
  icon: ReactNode;
  children: ReactNode;
  onClick: () => void;
  disabled?: boolean;
  title?: string | undefined;
  /** At the row's end: a muted word (its state, or why it is off), or a chevron. */
  aside?: ReactNode;
  [mark: `data-${string}`]: string | undefined;
}) {
  return (
    <RowButton icon={icon} aside={aside} disabled={disabled === true} title={title} onClick={onClick} {...data}>
      {children}
    </RowButton>
  );
}
