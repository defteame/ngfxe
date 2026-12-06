// SPDX-License-Identifier: MPL-2.0
// Fields by their group, in the catalogue's order: a select's option groups, a dialog's sections.

import type { FieldDef } from "../../../model/fields.ts";

export function fieldGroups(fields: readonly FieldDef[]): [group: string, fields: FieldDef[]][] {
  const out = new Map<string, FieldDef[]>();
  for (const f of fields) {
    const list = out.get(f.group);
    if (list === undefined) out.set(f.group, [f]);
    else list.push(f);
  }
  return [...out];
}
