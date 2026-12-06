// SPDX-License-Identifier: MPL-2.0
// A range facet: its two ends as written (numbers, or partial dates), applied as they are typed, and the span the rows
// that pass have, on one line whatever its length.

import { type ReactNode, memo, useMemo } from "react";

import { Input } from "@ngfxe/ui-kit/components/form";

import { formatPartialDate } from "../../../model/dates.ts";
import type { FieldDef } from "../../../model/fields.ts";
import { type Filtered, type RangeSel, rangeExtent } from "../../../model/list.ts";

export const RangeField = memo(function RangeField({
  def,
  filtered,
  sel,
  onChange,
}: {
  def: FieldDef;
  filtered: Filtered;
  sel: RangeSel;
  onChange: (next: RangeSel) => void;
}): ReactNode {
  const extent = useMemo(() => rangeExtent(filtered, def), [filtered, def]);
  const date = def.type === "date";
  const show = (v: string | null) => (v === null ? "" : date ? formatPartialDate(v) : v);
  // what the values span here, one line, whole in its tooltip
  const span =
    (extent.known === 0 ? "No value among these" : `${show(extent.min)} to ${show(extent.max)}`) +
    (extent.unknown > 0 ? ` · ${String(extent.unknown)} without` : "");
  const end = (which: "min" | "max") => (
    <Input
      aria-label={`${def.title}: ${which === "min" ? "from" : "to"}`}
      inputMode={date ? "text" : "decimal"}
      placeholder={which === "min" ? (extent.min ?? "From") : (extent.max ?? "To")}
      value={sel[which] ?? ""}
      onChange={(e) => onChange({ ...sel, [which]: e.target.value.trim() === "" ? null : e.target.value.trim() })}
    />
  );
  return (
    <fieldset className="flex flex-col gap-1.5">
      <legend className="sr-only">{def.title}</legend>
      <div className="flex items-center gap-2">
        {end("min")}
        <span aria-hidden="true" className="text-muted-foreground">
          –
        </span>
        {end("max")}
      </div>
      <p className="truncate text-note text-muted-foreground" title={span}>
        {span}
      </p>
      {date ? <p className="text-note text-muted-foreground">A year, a quarter (2004-Q2), a month or a day</p> : null}
    </fieldset>
  );
});
