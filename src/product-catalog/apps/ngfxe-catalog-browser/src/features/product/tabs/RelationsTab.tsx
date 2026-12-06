// SPDX-License-Identifier: MPL-2.0
// A product type's Relations tab: the catalog's statement, the types its builds, model or photo tie it to, and the
// nearest by shared hardware.

import { ScaleIcon, SparklesIcon } from "lucide-react";
import { type ReactNode, useMemo } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import {
  CellNote,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@ngfxe/ui-kit/components/table";

import { factsOf, int, map, maps, str, strs } from "../../../model/facts.ts";
import { similarity } from "../../../model/list.ts";
import { href } from "../../../model/routes.ts";
import { type ProductDetail, type ProductRow, cellOf } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { useLookups } from "../../../store/hooks.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { Section } from "../../../shared/ui/Section.tsx";
import { ProductLink } from "../../parts/index.ts";
import { Statements } from "./Statements.tsx";

/** The most nearest types listed. */
const NEAREST = 15;

/** What a product type is tied to: the catalog's stated relations, and the other types its files tie it to (the types
 *  its builds also serve, with a count of builds each; the one whose photo it shows; those showing its photo; those
 *  sold as the same model). */
function tiesOf(detail: ProductDetail, row: ProductRow, products: readonly ProductRow[]) {
  const id = detail.id;
  const relations = factsOf(map(detail.facts?.identity).relations);
  const served = new Map<string, number>();
  for (const b of maps(detail.builds?.builds)) {
    for (const d of strs(b.designators)) if (d !== id) served.set(d, (served.get(d) ?? 0) + 1);
  }
  const shows = str(cellOf(row, "photo_of"));
  const photoOf = shows !== id ? shows : null;
  const shownBy = products.filter((p) => cellOf(p, "photo_of") === id && p.id !== id);
  const sameModel = products.filter((p) => p.id !== id && p.model === row.model);
  return { relations, served, photoOf, shownBy, sameModel };
}

/** The Relations tab's count, as the other tabs have theirs: the relations stated, and the other types its files tie
 *  it to (the nearest by hardware are a ranking, not counted). */
export function relationsCount(detail: ProductDetail, row: ProductRow, products: readonly ProductRow[]): number {
  const t = tiesOf(detail, row, products);
  const tied = new Set([
    ...t.served.keys(),
    ...(t.photoOf === null ? [] : [t.photoOf]),
    ...t.shownBy.map((p) => p.id),
    ...t.sameModel.map((p) => p.id),
  ]);
  return t.relations.length + tied.size;
}

export function RelationsTab({ detail, row }: { detail: ProductDetail; row: ProductRow }): ReactNode {
  const lookups = useLookups();
  const id = detail.id;
  const { relations, served, photoOf, shownBy, sameModel } = tiesOf(detail, row, lookups.products);
  const nearest = useMemo(
    () =>
      lookups.products
        .filter((p) => p.id !== id)
        .map((p) => ({ p, ...similarity(p, row) }))
        .filter((x) => x.shared > 0)
        .sort((a, b) => b.similarity - a.similarity || b.shared - a.shared)
        .slice(0, NEAREST),
    [lookups, row, id],
  );
  const mine = strs(cellOf(row, "hardware")).length;
  const links = (ids: readonly string[]) => (
    <span className="flex flex-wrap gap-x-4 gap-y-1">
      {ids.map((d) => (
        <ProductLink key={d} id={d} />
      ))}
    </span>
  );
  return (
    <div className="flex flex-col gap-page-gap">
      <Section title="As the catalog states them">
        {relations.length === 0 ? (
          <p className="text-body text-muted-foreground">None stated.</p>
        ) : (
          <Statements statements={relations} self={id} />
        )}
      </Section>

      {served.size > 0 || photoOf !== null || shownBy.length > 0 || sameModel.length > 0 ? (
        <Section title="Tied by the files">
          <KeyValueList>
            {served.size > 0 ? (
              <KeyValue label="Its builds also serve">
                <span className="flex flex-wrap gap-x-4 gap-y-1">
                  {[...served].map(([d, n]) => (
                    <span key={d}>
                      {lookups.productById.has(d) ? <ProductLink id={d} /> : <span className="font-mono">{d}</span>}
                      <span className="text-note text-muted-foreground"> ({count(n, "build")})</span>
                    </span>
                  ))}
                </span>
              </KeyValue>
            ) : null}
            {sameModel.length > 0 ? (
              <KeyValue label={`Also sold as the ${row.model}`}>{links(sameModel.map((p) => p.id))}</KeyValue>
            ) : null}
            {photoOf !== null ? <KeyValue label="Shows the photo of">{links([photoOf])}</KeyValue> : null}
            {shownBy.length > 0 ? (
              <KeyValue label="Its photo is shown by">{links(shownBy.map((p) => p.id))}</KeyValue>
            ) : null}
          </KeyValueList>
        </Section>
      ) : null}

      <Section
        title="Nearest by hardware"
        note="The inventory items in common, as a share of what either carries"
        actions={
          <Link to={href.likeness(id)} className={buttonVariants({ variant: "outline", size: "sm" })}>
            <SparklesIcon aria-hidden="true" /> Rank all by likeness
          </Link>
        }
      >
        {nearest.length === 0 ? (
          <p className="text-body text-muted-foreground">No other product type shares an inventory item with it.</p>
        ) : (
          // narrow, the main ASIC folds under the product type
          <div className="@container/near">
            <Table data-testid="nearest">
              <TableHeader>
                <TableRow>
                  <TableHead>Product type</TableHead>
                  <TableHead keyed>Likeness</TableHead>
                  <TableHead>Items shared</TableHead>
                  <TableHead className="@max-xl/near:hidden">Main ASIC</TableHead>
                  <TableHead keyed>Builds</TableHead>
                  <TableHead keyed>
                    <span className="sr-only">Compare</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {nearest.map(({ p, shared, similarity: like }) => {
                  const asic = strs(cellOf(p, "main_asic")).join(", ");
                  return (
                    <TableRow key={p.id}>
                      <TableCell>
                        <ProductLink id={p.id} />
                        {asic === "" ? null : <CellNote className="@xl/near:hidden">{asic}</CellNote>}
                      </TableCell>
                      <TableCell keyed>
                        <span className="tabular-nums">{like}%</span>
                      </TableCell>
                      <TableCell>
                        <span className="tabular-nums">{shared}</span>{" "}
                        <span className="text-note text-muted-foreground">
                          of its {strs(cellOf(p, "hardware")).length}, of this one&rsquo;s {mine}
                        </span>
                      </TableCell>
                      <TableCell className="@max-xl/near:hidden">{asic}</TableCell>
                      <TableCell keyed>
                        <span className="tabular-nums">{int(cellOf(p, "builds")) ?? 0}</span>
                      </TableCell>
                      <TableCell keyed>
                        <Link
                          to={href.compare([id, p.id])}
                          className={buttonVariants({ variant: "ghost", size: "sm" })}
                        >
                          <ScaleIcon aria-hidden="true" /> Compare
                        </Link>
                      </TableCell>
                    </TableRow>
                  );
                })}
              </TableBody>
            </Table>
          </div>
        )}
      </Section>
    </div>
  );
}
