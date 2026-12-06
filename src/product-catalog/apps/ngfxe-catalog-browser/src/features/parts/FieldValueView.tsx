// SPDX-License-Identifier: MPL-2.0
// A field's full value, for a page or the compare.

import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";

import type { FieldDef } from "../../model/fields.ts";
import { valueLabel, valueText } from "../../model/list.ts";
import type { FieldValue } from "../../model/wire.ts";
import { ItemLink } from "./ItemLink.tsx";
import { NotRecorded } from "./NotRecorded.tsx";
import { ProductLink } from "./ProductLink.tsx";

/** A field's full value, for a page or the compare: lists as badges, items and product types as links, nothing as
 *  not recorded. */
export function FieldValueView({ def, value }: { def: FieldDef; value: FieldValue | undefined }): ReactNode {
  if (value === null || value === undefined || value === "" || (Array.isArray(value) && value.length === 0)) {
    return <NotRecorded />;
  }
  if (Array.isArray(value)) {
    if (def.type === "items" || def.type === "products") {
      return (
        <span className="flex flex-wrap gap-x-3 gap-y-1">
          {value.map((v) => (def.type === "items" ? <ItemLink key={v} id={v} /> : <ProductLink key={v} id={v} />))}
        </span>
      );
    }
    return (
      <span className="flex flex-wrap gap-1">
        {value.map((v) => (
          <Badge key={v} variant="outline">
            {def.mono === true ? <span className="font-mono">{valueLabel(def, v)}</span> : valueLabel(def, v)}
          </Badge>
        ))}
      </span>
    );
  }
  const text = valueText(def, value);
  return <span className={def.mono === true ? "font-mono" : undefined}>{text}</span>;
}
