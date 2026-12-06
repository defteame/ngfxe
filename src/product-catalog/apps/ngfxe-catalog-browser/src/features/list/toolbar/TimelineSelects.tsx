// SPDX-License-Identifier: MPL-2.0
// The timeline's date field and its lanes, the list's first grouping (its second stays for the table and the gallery).

import { type ReactNode, useId } from "react";

import { Label } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { FieldDef } from "../../../model/fields.ts";

export function TimelineSelects(props: {
  axis: string;
  axes: readonly FieldDef[];
  onAxis: (field: string) => void;
  group: readonly string[];
  /** The fields that make lanes, the usual ones first. */
  lanes: readonly FieldDef[];
  onGroup: (group: string[]) => void;
}): ReactNode {
  const id = useId();
  const { group } = props;
  return (
    <>
      <div className="flex items-center gap-2">
        <Label htmlFor={`${id}-axis`}>Along</Label>
        <NativeSelect
          wrapperClassName="max-w-44"
          id={`${id}-axis`}
          data-select="axis"
          value={props.axis}
          onChange={(e) => props.onAxis(e.target.value)}
        >
          {props.axes.map((def) => (
            <NativeSelectOption key={def.id} value={def.id}>
              {def.title}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      <div className="flex items-center gap-2">
        <Label htmlFor={`${id}-lanes`}>Lanes</Label>
        <NativeSelect
          wrapperClassName="max-w-44"
          id={`${id}-lanes`}
          data-select="lanes"
          value={group[0] ?? ""}
          onChange={(e) => {
            const v = e.target.value;
            props.onGroup(v === "" ? [] : [v, ...group.slice(1).filter((g) => g !== v)]);
          }}
        >
          <NativeSelectOption value="">One lane</NativeSelectOption>
          {props.lanes.map((def) => (
            <NativeSelectOption key={def.id} value={def.id}>
              {def.title}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
    </>
  );
}
