// SPDX-License-Identifier: MPL-2.0
// A facet's value: its check (one of the facet's ticked values must hold), its count, and its leave-out toggle (no
// row that holds it passes). The count and the toggle stand beside the check's row, not in it: the row is then not the
// last in its box, so it keeps the room below it that sets the values a finger's pitch apart (the kit's check row
// gives the last in its cell none).

import { BanIcon } from "lucide-react";
import { type ReactNode, memo } from "react";

import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { RowIconButton } from "@ngfxe/ui-kit/components/list";
import { cn } from "@ngfxe/ui-kit/utils";

export type ValueChoice = "include" | "exclude" | "none";

export const ValueRow = memo(function ValueRow({
  value,
  label,
  count,
  included,
  excluded,
  mono,
  onChoose,
}: {
  value: string;
  label: string;
  count: number;
  included: boolean;
  excluded: boolean;
  /** A literal value (a part's id), in the mono face. */
  mono: boolean;
  onChoose: (value: string, how: ValueChoice) => void;
}): ReactNode {
  return (
    <div data-value={value} className="flex min-w-0 items-start gap-2.5">
      <CheckRow
        className="flex-1"
        checked={included}
        onCheckedChange={() => onChoose(value, included ? "none" : "include")}
      >
        <span
          className={cn(
            "break-words",
            (count === 0 || value === "") && !included && "text-muted-foreground",
            excluded && "text-muted-foreground line-through",
            mono && "font-mono",
          )}
        >
          {label}
        </span>
      </CheckRow>
      {/* centred on the words' first line, as a check row's own end is: below the room the row leads its words with
          where it has two columns */}
      <span className="flex h-(--text-body--line-height) shrink-0 items-center gap-1 @lg:mt-(--spacing-field-lead)">
        <span className="text-note text-muted-foreground tabular-nums" data-count={count}>
          {count}
        </span>
        <RowIconButton
          label={`Leave out ${label}`}
          aria-pressed={excluded}
          onClick={() => onChoose(value, excluded ? "none" : "exclude")}
        >
          <BanIcon aria-hidden="true" />
        </RowIconButton>
      </span>
    </div>
  );
});
