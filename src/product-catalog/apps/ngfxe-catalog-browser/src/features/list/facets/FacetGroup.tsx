// SPDX-License-Identifier: MPL-2.0
// One facet, folded or open: its values with their counts over the rows that pass every other filter, or a range. A
// value ticked, left out or unticked here stays in its place, and every value is listed (at zero where no row would
// pass), so a tick never moves what is under the pointer.

import { type MouseEvent, type ReactNode, memo, useMemo, useState } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Collapsible } from "@ngfxe/ui-kit/components/collapsible";
import { Input } from "@ngfxe/ui-kit/components/form";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";

import type { FieldDef } from "../../../model/fields.ts";
import {
  type FacetSel,
  type Filtered,
  type RangeSel,
  facetCounts,
  facetShown,
  valueLabel,
} from "../../../model/list.ts";
import { RangeField } from "./RangeField.tsx";
import { type ValueChoice, ValueRow } from "./ValueRow.tsx";

/** How many values a facet lists until *Show all*. */
const SHOWN = 8;

const NO_VALUES: FacetSel = { include: [], exclude: [] };
const NO_RANGE: RangeSel = { min: null, max: null };

function Values({
  def,
  filtered,
  sel,
  onChange,
}: {
  def: FieldDef;
  filtered: Filtered;
  sel: FacetSel;
  onChange: (next: FacetSel) => void;
}) {
  const [all, setAll] = useState(false);
  const [find, setFind] = useState("");
  // values changed here stay shown until *Show fewer*
  const [touched, setTouched] = useState<ReadonlySet<string>>(() => new Set());
  const counts = useMemo(() => facetCounts(filtered, def, sel, { every: true }), [filtered, def, sel]);
  const needle = find.trim().toLowerCase();
  const matching =
    needle === ""
      ? counts
      : counts.filter(
          (c) => c.value.toLowerCase().includes(needle) || valueLabel(def, c.value).toLowerCase().includes(needle),
        );
  const shown =
    all || needle !== ""
      ? matching
      : facetShown(matching, new Set([...sel.include, ...sel.exclude, ...touched]), SHOWN);
  const choose = (value: string, how: ValueChoice) => {
    setTouched((before) => (before.has(value) ? before : new Set(before).add(value)));
    const rest = (list: readonly string[]) => list.filter((v) => v !== value);
    onChange({
      include: how === "include" ? [...rest(sel.include), value] : rest(sel.include),
      exclude: how === "exclude" ? [...rest(sel.exclude), value] : rest(sel.exclude),
    });
  };
  return (
    <fieldset className="flex flex-col">
      <legend className="sr-only">{def.title}</legend>
      {counts.length > SHOWN ? (
        <Input
          type="search"
          aria-label={`Find a value of ${def.title}`}
          placeholder={`Find among ${counts.length}`}
          value={find}
          onChange={(e) => setFind(e.target.value)}
          className="mb-section-gap"
        />
      ) : null}
      {shown.map(({ value, count }) => (
        <ValueRow
          key={value}
          value={value}
          label={valueLabel(def, value)}
          count={count}
          included={sel.include.includes(value)}
          excluded={sel.exclude.includes(value)}
          mono={def.mono === true}
          onChoose={choose}
        />
      ))}
      {matching.length === 0 ? <p className="text-note text-muted-foreground">No value has that name</p> : null}
      {needle === "" && matching.length > shown.length ? (
        <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll(true)}>
          Show all {matching.length}
        </Button>
      ) : null}
      {all && needle === "" && counts.length > SHOWN ? (
        <Button
          variant="ghost"
          size="sm"
          className="self-start"
          onClick={() => {
            setAll(false);
            setTouched(new Set());
          }}
        >
          Show fewer
        </Button>
      ) : null}
    </fieldset>
  );
}

export const FacetGroup = memo(function FacetGroup({
  def,
  open,
  onToggle,
  filtered,
  values,
  range,
  note,
  onValues,
  onRange,
}: {
  def: FieldDef;
  open: boolean;
  /** Folds or opens it (`open`: whether it is open now). */
  onToggle: (id: string, open: boolean) => void;
  filtered: Filtered;
  values: FacetSel | undefined;
  range: RangeSel | undefined;
  /** What the facet holds, said while it is folded. */
  note: string;
  onValues: (id: string, next: FacetSel) => void;
  onRange: (id: string, next: RangeSel) => void;
}): ReactNode {
  const ticks =
    def.facet === "range"
      ? range === undefined
        ? 0
        : 1
      : (values?.include.length ?? 0) + (values?.exclude.length ?? 0);
  // the summary's press is the facet's own: its open state is the panel's
  const onClick = (e: MouseEvent<HTMLElement>) => {
    const summary = (e.target as Element).closest("summary");
    if (summary?.parentElement !== e.currentTarget) return;
    e.preventDefault();
    onToggle(def.id, open);
  };
  const summary = (
    <span className="flex min-h-target min-w-0 items-center gap-2">
      <SectionLabel asChild>
        <span>{def.title}</span>
      </SectionLabel>
      {ticks > 0 ? (
        <Badge variant="secondary" className="tabular-nums">
          {ticks}
        </Badge>
      ) : open ? null : (
        <span className="truncate text-note text-muted-foreground" title={note}>
          {note}
        </span>
      )}
    </span>
  );
  return (
    <section data-facet={def.id} data-open={open} className="border-b py-2 last:border-b-0">
      <Collapsible variant="plain" open={open} onClick={onClick} summary={summary}>
        {open ? (
          <div className="pt-1">
            {def.facet === "range" ? (
              <RangeField
                def={def}
                filtered={filtered}
                sel={range ?? NO_RANGE}
                onChange={(next) => onRange(def.id, next)}
              />
            ) : (
              <Values
                def={def}
                filtered={filtered}
                sel={values ?? NO_VALUES}
                onChange={(next) => onValues(def.id, next)}
              />
            )}
          </div>
        ) : null}
      </Collapsible>
    </section>
  );
});
