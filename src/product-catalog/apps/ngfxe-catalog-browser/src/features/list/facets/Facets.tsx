// SPDX-License-Identifier: MPL-2.0
// The list's facets, built from its fields: values with counts, and ranges for numbers and dates. Ticked values in a
// facet are alternatives; a value left out excludes its rows. Which facets are open is kept in this browser; one that
// filters, or was used since the page opened, stays open, so unticking its last value folds nothing under the pointer.

import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Input } from "@ngfxe/ui-kit/components/form";

import type { Catalogue, FieldDef } from "../../../model/fields.ts";
import {
  type FacetSel,
  type Filtered,
  type ListState,
  type RangeSel,
  facetFields,
  facetValues,
  isActive,
} from "../../../model/list.ts";
import { type Row, cellOf } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { usePref } from "../../../store/prefs.ts";
import { FacetGroup } from "./FacetGroup.tsx";

/** A copy of `record` with `key` set, or removed when `value` is null. */
function put<T>(record: Readonly<Record<string, T>>, key: string, value: T | null): Record<string, T> {
  const rest = Object.fromEntries(Object.entries(record).filter(([k]) => k !== key));
  return value === null ? rest : { ...rest, [key]: value };
}

/** What a folded facet holds: how many values the whole list has, or that it is a range. */
function noteOf(def: FieldDef, rows: readonly Row[]): string {
  if (def.facet === "range") return "A range";
  const seen = new Set<string>();
  for (const row of rows) for (const v of facetValues(cellOf(row, def.id))) seen.add(v);
  return count(seen.size, "value");
}

export function Facets({
  catalogue,
  filtered,
  state,
  onState,
}: {
  catalogue: Catalogue;
  filtered: Filtered;
  state: ListState;
  onState: (next: ListState) => void;
}): ReactNode {
  const [chosen, setChosen] = usePref(`facets.${catalogue.list}`);
  const open = chosen ?? catalogue.defaultFacets;
  const [kept, setKept] = useState<ReadonlySet<string>>(() => new Set());
  const [find, setFind] = useState("");
  const facets = useMemo(() => facetFields(catalogue), [catalogue]);
  const all = filtered.all;
  const notes = useMemo(() => new Map(facets.map((def) => [def.id, noteOf(def, all)])), [facets, all]);
  // the callbacks stay the same while the state changes, so a facet that did not change is not drawn again
  const latest = useRef({ state, onState });
  useEffect(() => {
    latest.current = { state, onState };
  });
  const keep = (id: string) => setKept((before) => (before.has(id) ? before : new Set(before).add(id)));
  const onValues = useCallback((id: string, next: FacetSel) => {
    keep(id);
    const { state: s, onState: write } = latest.current;
    write({ ...s, facets: put(s.facets, id, isActive(next) ? next : null) });
  }, []);
  const onRange = useCallback((id: string, next: RangeSel) => {
    keep(id);
    const { state: s, onState: write } = latest.current;
    write({ ...s, ranges: put(s.ranges, id, isActive(next) ? next : null) });
  }, []);
  const onToggle = useCallback(
    (id: string, wasOpen: boolean) => {
      setKept((before) => {
        if (!before.has(id)) return before;
        const next = new Set(before);
        next.delete(id);
        return next;
      });
      setChosen((before) => {
        const was = (before ?? catalogue.defaultFacets).filter((x) => x !== id);
        return wasOpen ? was : [...was, id];
      });
    },
    [catalogue, setChosen],
  );
  const needle = find.trim().toLowerCase();
  const shown = facets.filter((f) => needle === "" || `${f.title} ${f.id} ${f.group}`.toLowerCase().includes(needle));
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 px-pad py-2 hairline-b">
        <Input
          type="search"
          aria-label="Find a filter"
          placeholder={`Find among ${facets.length} filters`}
          value={find}
          onChange={(e) => setFind(e.target.value)}
        />
      </div>
      {/* no scroll anchoring: a tick never changes a facet's length, and anchoring would follow a value that another
          facet's new counts moved */}
      <div
        data-testid="facets"
        data-scroller="facets"
        style={{ overflowAnchor: "none", scrollbarGutter: "stable" }}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-pad"
      >
        {shown.map((def) => {
          const values = state.facets[def.id];
          const range = state.ranges[def.id];
          const active = isActive(def.facet === "range" ? range : values);
          return (
            <FacetGroup
              key={def.id}
              def={def}
              open={open.includes(def.id) || kept.has(def.id) || active || needle !== ""}
              onToggle={onToggle}
              filtered={filtered}
              values={values}
              range={active ? range : undefined}
              note={notes.get(def.id) ?? ""}
              onValues={onValues}
              onRange={onRange}
            />
          );
        })}
        {shown.length === 0 ? <p className="py-3 text-note text-muted-foreground">No filter has that name.</p> : null}
      </div>
    </div>
  );
}
