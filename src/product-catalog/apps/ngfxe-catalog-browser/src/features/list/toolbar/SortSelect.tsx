// SPDX-License-Identifier: MPL-2.0
// The list's order: a field, and which way. A table's heading sorts it too, and Shift adds a key.

import { ArrowDownWideNarrowIcon } from "lucide-react";
import { type ReactNode, useId } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Label } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOptGroup, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { FieldDef } from "../../../model/fields.ts";
import type { SortKey } from "../../../model/list.ts";
import { fieldGroups } from "./fieldGroups.ts";

export function SortSelect({
  fields,
  sort,
  byDate,
  onChange,
}: {
  fields: readonly FieldDef[];
  sort: readonly SortKey[];
  /** The order with no sort chosen: by date, else the usual one. */
  byDate: boolean;
  onChange: (sort: SortKey[]) => void;
}): ReactNode {
  const id = useId();
  const first = sort[0];
  return (
    <div className="flex items-center gap-2">
      <Label htmlFor={id}>Sort</Label>
      <NativeSelect
        wrapperClassName="max-w-44"
        id={id}
        data-select="sort"
        value={first?.field ?? ""}
        onChange={(e) => onChange(e.target.value === "" ? [] : [{ field: e.target.value, desc: first?.desc ?? false }])}
      >
        <NativeSelectOption value="">{byDate ? "Date" : "Usual order"}</NativeSelectOption>
        {fieldGroups(fields).map(([group, defs]) => (
          <NativeSelectOptGroup key={group} label={group}>
            {defs.map((f) => (
              <NativeSelectOption key={f.id} value={f.id}>
                {f.title}
              </NativeSelectOption>
            ))}
          </NativeSelectOptGroup>
        ))}
      </NativeSelect>
      {first === undefined ? null : (
        <Button
          variant="outline"
          size="icon"
          aria-label="Descending"
          aria-pressed={first.desc}
          onClick={() => onChange(sort.map((k, i) => (i === 0 ? { ...k, desc: !k.desc } : k)))}
        >
          <ArrowDownWideNarrowIcon aria-hidden="true" />
        </Button>
      )}
    </div>
  );
}
