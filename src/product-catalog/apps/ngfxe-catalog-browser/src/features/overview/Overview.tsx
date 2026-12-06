// SPDX-License-Identifier: MPL-2.0
// The overview: the catalog's headline figures, then the product types by summary field and by year, and the inventory
// by kind. Every figure and bar links to the list it counts.

import { type ReactNode, useMemo } from "react";

import type { Catalogue } from "../../model/fields.ts";
import { applyFilters, emptyState, facetCounts, valueLabel } from "../../model/list.ts";
import { type ListName, href } from "../../model/routes.ts";
import type { ProductRow, Row } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { useLookups } from "../../store/hooks.ts";
import { type Bar, Bars } from "../../shared/ui/Bars.tsx";
import { Columns } from "../../shared/ui/Columns.tsx";
import { Page } from "../../shared/ui/Page.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { Section } from "../../shared/ui/Section.tsx";
import { Figures } from "./Figures.tsx";

/** A field's values as bars, each a link to its facet: in the facet's order, the first `top` alone. */
function bars(rows: readonly Row[], catalogue: Catalogue, field: string, list: ListName, top?: number): Bar[] {
  const def = catalogue.get(field);
  if (def === undefined) return [];
  const counts = facetCounts(applyFilters(rows, emptyState(), { catalogue }), def);
  return counts.slice(0, top).map((c) => ({
    label: valueLabel(def, c.value),
    value: c.count,
    href: href.facet(list, def.id, c.value),
  }));
}

/** The product types by year, every year between the first and the last a column. */
function yearColumns(products: readonly ProductRow[]): Bar[] {
  const counts = new Map<number, number>();
  for (const r of products) if (r.year !== null) counts.set(r.year, (counts.get(r.year) ?? 0) + 1);
  const years = [...counts.keys()].sort((a, b) => a - b);
  const out: Bar[] = [];
  for (let y = years[0] ?? 0; y <= (years.at(-1) ?? -1); y++)
    out.push({
      label: String(y),
      value: counts.get(y) ?? 0,
      href: href.products({ ranges: { year: { min: String(y), max: String(y) } } }),
    });
  return out;
}

export function Overview(): ReactNode {
  const { products, items, productCatalogue: pc, hardwareCatalogue: hc } = useLookups();
  const years = useMemo(() => yearColumns(products), [products]);
  const by = (title: string, field: string, note?: string, top?: number) => (
    <Section key={field} title={title} note={note} data-bars={field}>
      <Bars bars={bars(products, pc, field, "products", top)} />
    </Section>
  );
  return (
    <Page name="overview">
      <PageHead title="Overview" note={count(products.length, "product type")} />
      <Figures />
      <div className="grid grid-cols-1 gap-x-8 gap-y-page-gap @5xl/page:grid-cols-2 @7xl/page:grid-cols-3">
        {by("By generation", "generation")}
        {by("By family", "family", "The main ASIC's line")}
        {by("By category", "category")}
        {by("By census", "census", "What the firmware census holds")}
        {by("By documents", "documents", "The service documents read")}
        {by("By node arrangement", "arrangement")}
      </div>
      <Section title="By year" note="Of the release, else the announcement, else the first build, else the documents">
        {years.length > 0 ? <Columns columns={years} /> : <p className="text-body text-muted-foreground">None.</p>}
      </Section>
      <div className="grid grid-cols-1 gap-x-8 gap-y-page-gap @5xl/page:grid-cols-2 @7xl/page:grid-cols-3">
        {by("By UI platform", "ui", "The twelve commonest", 12)}
        {by("By radio system", "radio")}
        <Section title="Hardware by kind" data-bars="kind">
          <Bars bars={bars(items, hc, "kind", "hardware")} wide />
        </Section>
      </div>
    </Page>
  );
}
