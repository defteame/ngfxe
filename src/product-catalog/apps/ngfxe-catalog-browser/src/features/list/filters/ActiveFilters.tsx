// SPDX-License-Identifier: MPL-2.0
// The filters in force, a chip each, and *Remove all*, after what leads the row (the Filters button, the count); and
// what the query could not read. A chip's button writes the state without its filter (a query term's edits the
// query's text, `model/chips.ts`).

import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { type ActiveFilter, filterLabel } from "../../../model/chips.ts";
import type { Issue } from "../../../model/filter.ts";
import { FilterChip } from "../../../shared/ui/FilterChip.tsx";

export function ActiveFilters({
  lead,
  filters,
  issues,
  onRemove,
  onRemoveAll,
  end,
}: {
  /** What leads the row: the Filters button and the list's count. */
  lead: ReactNode;
  filters: readonly ActiveFilter[];
  issues: readonly Issue[];
  onRemove: (filter: ActiveFilter) => void;
  onRemoveAll: () => void;
  /** What stands at the row's end. */
  end?: ReactNode;
}): ReactNode {
  return (
    <div className="flex min-h-input flex-wrap items-center gap-x-3 gap-y-1">
      {lead}
      {filters.length > 0 ? (
        <div role="group" aria-label="Filters in force" data-testid="filters" className="contents">
          {filters.map((f) => {
            const label = filterLabel(f);
            return (
              <FilterChip
                key={f.key}
                data-chip={f.key}
                remove={`Remove ${label}`}
                onRemove={() => onRemove(f)}
                title={f.where.kind === "query" ? `${label} (${f.where.term.text})` : label}
              >
                {label}
              </FilterChip>
            );
          })}
          <Button variant="ghost" size="sm" data-testid="remove-all" onClick={onRemoveAll}>
            Remove all
          </Button>
        </div>
      ) : null}
      {end}
      {issues.length > 0 ? (
        <p
          role="status"
          data-testid="issues"
          title={issues.map((i) => i.message).join("\n")}
          className="min-w-0 basis-full text-note text-warning"
        >
          {issues.map((i) => i.message).join(". ")}.
        </p>
      ) : null}
    </div>
  );
}
