// SPDX-License-Identifier: MPL-2.0
// The list's grouping: a field, then a second one within it.

import { type ReactNode, useId } from "react";

import { Label } from "@ngfxe/ui-kit/components/form";
import { NativeSelect, NativeSelectOptGroup, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { FieldDef } from "../../../model/fields.ts";
import { fieldGroups } from "./fieldGroups.ts";

function Options({ fields, without }: { fields: readonly FieldDef[]; without?: string | undefined }) {
  return (
    <>
      <NativeSelectOption value="">None</NativeSelectOption>
      {fieldGroups(fields.filter((f) => f.id !== without)).map(([group, defs]) => (
        <NativeSelectOptGroup key={group} label={group}>
          {defs.map((f) => (
            <NativeSelectOption key={f.id} value={f.id}>
              {f.title}
            </NativeSelectOption>
          ))}
        </NativeSelectOptGroup>
      ))}
    </>
  );
}

export function GroupSelect({
  fields,
  group,
  onChange,
}: {
  fields: readonly FieldDef[];
  group: readonly string[];
  onChange: (group: string[]) => void;
}): ReactNode {
  const id = useId();
  const [first, second] = group;
  return (
    <div className="flex items-center gap-2">
      <Label htmlFor={`${id}-1`}>Group</Label>
      <NativeSelect
        wrapperClassName="max-w-44"
        id={`${id}-1`}
        data-select="group"
        value={first ?? ""}
        onChange={(e) => {
          const v = e.target.value;
          onChange(v === "" ? [] : [v, ...group.slice(1).filter((g) => g !== v)]);
        }}
      >
        <Options fields={fields} />
      </NativeSelect>
      {first === undefined ? null : (
        <>
          <Label htmlFor={`${id}-2`}>then</Label>
          <NativeSelect
            wrapperClassName="max-w-44"
            id={`${id}-2`}
            data-select="group-then"
            value={second ?? ""}
            onChange={(e) => onChange(e.target.value === "" ? [first] : [first, e.target.value])}
          >
            <Options fields={fields} without={first} />
          </NativeSelect>
        </>
      )}
    </div>
  );
}
