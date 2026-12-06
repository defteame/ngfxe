// SPDX-License-Identifier: MPL-2.0
// A product type's short readings: the summary's fields and what the generator derives, the ones it holds, in two
// columns where there is room.

import type { ReactNode } from "react";

import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { KeyValue, KeyValueGrid, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import { READINGS } from "../../../model/compareRows.ts";
import { type ProductRow, cellOf } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { useLookups } from "../../../store/hooks.ts";
import { FieldValueView } from "../../parts/index.ts";

export function Readings({
  row,
  open,
  onToggle,
}: {
  row: ProductRow;
  open: boolean;
  onToggle: (open: boolean) => void;
}): ReactNode {
  const catalogue = useLookups().productCatalogue;
  const shown = READINGS.flatMap((id) => {
    const def = catalogue.get(id);
    const value = def === undefined ? undefined : cellOf(row, def.id);
    const none = value === null || value === undefined || (Array.isArray(value) && value.length === 0);
    return def === undefined || none ? [] : [{ def, value }];
  });
  const half = Math.ceil(shown.length / 2);
  return (
    <Collapsible
      variant="box"
      data-section="readings"
      open={open}
      onToggle={(e) => {
        if (e.currentTarget.open !== open) onToggle(e.currentTarget.open);
      }}
      summary={
        <span className="flex min-w-0 flex-1 flex-wrap items-baseline justify-between gap-x-3">
          <span className="font-strong">Short readings</span>
          <span className="text-note text-muted-foreground tabular-nums">{count(shown.length, "reading")}</span>
        </span>
      }
    >
      <div className="border-t px-4 py-3" data-testid="readings">
        {/* one name column where the lists stand one over the other, a column each where they stand side by side */}
        <KeyValueGrid className="gap-y-1.5 @4xl:grid-cols-[max-content_minmax(0,1fr)_max-content_minmax(0,1fr)] @4xl:gap-x-6">
          {[shown.slice(0, half), shown.slice(half)].map((part, i) => (
            <KeyValueList key={i} layout="shared" className="@4xl:col-span-2">
              {part.map(({ def, value }) => (
                <KeyValue key={def.id} label={def.title}>
                  <FieldValueView def={def} value={value} />
                </KeyValue>
              ))}
            </KeyValueList>
          ))}
        </KeyValueGrid>
      </div>
    </Collapsible>
  );
}
