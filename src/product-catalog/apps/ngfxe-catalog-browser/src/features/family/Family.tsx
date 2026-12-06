// SPDX-License-Identifier: MPL-2.0
// A model and its family (`/products/<designator>/family`): the model's product types and how each relates to it; the
// models of its line, its predecessor and successor, and those announced the same day; and the models on the same
// engine (main ASIC), with the inventory items each shares. The line and lineage come from the specification.

import { SparklesIcon } from "lucide-react";
import { Fragment, type ReactNode, useMemo } from "react";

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

import { type Phone, inheritsFrom, phoneOf } from "../../model/account.ts";
import { comparePartialDates, formatPartialDate } from "../../model/dates.ts";
import { str, strs } from "../../model/facts.ts";
import { typesParts } from "../../model/fold.ts";
import { productKey } from "../../model/keys.ts";
import { similarity } from "../../model/list.ts";
import { type Route, href } from "../../model/routes.ts";
import { natural } from "../../model/sort.ts";
import { type ProductDetail, type ProductRow, cellOf } from "../../model/wire.ts";
import { useLookups, useResources } from "../../store/hooks.ts";
import { Empty } from "../../shared/ui/Empty.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { Page } from "../../shared/ui/Page.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { Section } from "../../shared/ui/Section.tsx";
import { CELL_LINK, CRUMB_LINK } from "../../shared/ui/links.ts";
import { EvidenceTag, RichText } from "../parts/index.ts";
import { ModelTile } from "./ModelTile.tsx";
import { TypeCard } from "./TypeCard.tsx";

/** The most models on the same engine listed. */
const ENGINE_ROWS = 15;

const byModel = (a: ProductRow, b: ProductRow) => natural(a.model, b.model);

/** By announcement, the undated last. */
function byAnnounced(a: ProductRow, b: ProductRow): number {
  const x = str(cellOf(a, "announced"));
  const y = str(cellOf(b, "announced"));
  return x === null || y === null ? (x === null ? 1 : 0) - (y === null ? 1 : 0) : comparePartialDates(x, y);
}

export function Family({ route }: { route: Extract<Route, { page: "family" }> }): ReactNode {
  const { id } = route;
  const lookups = useLookups();
  const row = lookups.productById.get(id);
  const types = row === undefined || row.types.length === 0 ? [id] : row.types;
  const reads = useResources(types.filter((t) => lookups.productById.has(t)).map(productKey));
  const leadId = types[0] ?? id;
  const lead = lookups.productById.get(leadId) ?? row;
  const models = useMemo(() => lookups.products.filter((r) => r.fold === r.id), [lookups.products]);

  if (row === undefined || lead === undefined) {
    return (
      <Page name="family">
        <PageHead title={id} />
        <Empty
          title={`No product type is called ${id}`}
          action={
            <Link to={href.products()} className={buttonVariants({ variant: "outline" })}>
              To the product types
            </Link>
          }
        />
      </Page>
    );
  }
  const details = new Map<string, ProductDetail>();
  for (const t of types) {
    const value = reads.get(productKey(t))?.value;
    if (value != null) details.set(t, value);
  }
  // each type as its page shows it, with its model's sections through `same_as`
  const phones = new Map<string, Phone>();
  for (const [t, d] of details)
    phones.set(t, phoneOf(d, new Map(inheritsFrom(d.facts).map((x) => [x, details.get(x) ?? null]))));
  const line = str(cellOf(lead, "line"));
  const inLine = line === null ? [] : models.filter((m) => cellOf(m, "line") === line).sort(byAnnounced);
  // the models announced the same day, where the date is known to the day
  const announced = str(cellOf(lead, "announced"));
  const sameDay =
    announced?.length !== 10 ? [] : models.filter((m) => cellOf(m, "announced") === announced && m.id !== leadId);
  // the engine (the main ASIC items of the hardware list) and the other models that carry one of them
  const engine = strs(cellOf(lead, "hw.soc"));
  const sameEngine =
    engine.length === 0
      ? []
      : models
          .filter((m) => m.id !== leadId && strs(cellOf(m, "hw.soc")).some((i) => engine.includes(i)))
          .map((m) => ({ m, ...similarity(m, lead) }))
          .sort((a, b) => b.shared - a.shared || byModel(a.m, b.m));
  const leadPhone = phones.get(leadId) ?? null;
  const lineage = (key: "predecessor" | "successor", title: string) => {
    const s = leadPhone?.spec.cells.find((c) => c.key === key)?.statements[0];
    return (
      <KeyValue label={title} data-lineage={key}>
        {s === undefined ? (
          <span className="text-muted-foreground">reading…</span>
        ) : (
          <>
            {s.value === null ? (
              <span className="text-muted-foreground">{s.note ?? "No source read names one"}</span>
            ) : (
              <RichText text={s.value} self={leadId} />
            )}{" "}
            <EvidenceTag evidence={s.evidence} />
          </>
        )}
      </KeyValue>
    );
  };
  const items = strs(cellOf(lead, "hardware")).length;
  const socNames = engine.map((i) => lookups.itemById.get(i)?.name ?? i).join(", ");

  return (
    <Page name="family">
      <PageHead
        crumbs={[
          <Link key="list" to={href.products()} className={CRUMB_LINK}>
            Products
          </Link>,
          <Link key="type" to={href.product(id)} className={CRUMB_LINK}>
            {row.model} <span className="font-mono">{id}</span>
          </Link>,
        ]}
        title={`The Nokia ${lead.model} and its family`}
      />
      <div className="@container flex flex-col gap-page-gap" data-testid="family" data-product={id}>
        <Section
          title="Product types"
          note="A variant shows its model's account, specification and pictures unless it has its own"
        >
          <ul className="grid grid-cols-1 gap-3 @3xl:grid-cols-2 @6xl:grid-cols-3" data-testid="types">
            {types.map((t) => {
              const r = lookups.productById.get(t);
              return r === undefined ? null : (
                <TypeCard
                  key={t}
                  row={r}
                  detail={details.get(t)}
                  read={reads.get(productKey(t))}
                  phone={phones.get(t) ?? null}
                  lead={leadId}
                  current={t === id}
                />
              );
            })}
          </ul>
        </Section>

        <div className="grid grid-cols-1 gap-x-8 gap-y-page-gap @5xl:grid-cols-2">
          <Section title="Its line" note={line === null ? undefined : `${line}, by announcement`}>
            <div className="flex flex-col gap-4 text-body" data-testid="line">
              {line === null ? (
                <p className="text-muted-foreground">
                  Not written yet <EvidenceTag evidence="[U]" />: the specification names its line once written.
                </p>
              ) : (
                <div className="flex flex-wrap gap-2">
                  {inLine.map((m) => (
                    <ModelTile key={m.id} row={m} current={m.id === leadId} />
                  ))}
                </div>
              )}
              <KeyValueList>
                {lineage("predecessor", "Predecessor")}
                {lineage("successor", "Successor")}
              </KeyValueList>
              {sameDay.length > 0 ? (
                <div className="flex flex-col gap-2" data-testid="same-day">
                  <span className="text-note text-muted-foreground">
                    Announced the same day, {formatPartialDate(announced ?? "")}
                  </span>
                  <div className="flex flex-wrap gap-2">
                    {sameDay.map((m) => (
                      <ModelTile key={m.id} row={m} current={false} />
                    ))}
                  </div>
                </div>
              ) : null}
            </div>
          </Section>

          <Section
            title="On the same engine"
            note={engine.length === 0 ? undefined : `${socNames}, by the hardware list`}
            actions={
              <Link to={href.likeness(leadId)} className={buttonVariants({ variant: "outline", size: "sm" })}>
                <SparklesIcon aria-hidden="true" /> Rank all by likeness
              </Link>
            }
          >
            {engine.length === 0 ? (
              <p className="text-body text-muted-foreground">Its main ASIC is not in the hardware list.</p>
            ) : sameEngine.length === 0 ? (
              <p className="text-body text-muted-foreground">No other model carries {socNames}.</p>
            ) : (
              // narrow, the announce date folds under the model's name
              <div className="@container/engine flex flex-col gap-2">
                <Table data-testid="same-engine">
                  <TableHeader>
                    <TableRow>
                      <TableHead>Model</TableHead>
                      <TableHead>Types</TableHead>
                      <TableHead keyed className="@max-md/engine:hidden">
                        Announced
                      </TableHead>
                      <TableHead keyed>Items shared</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {sameEngine.slice(0, ENGINE_ROWS).map(({ m, shared }) => {
                      const announcedOn = str(cellOf(m, "announced"));
                      const date =
                        announcedOn === null ? null : (
                          <span className="tabular-nums">{formatPartialDate(announcedOn)}</span>
                        );
                      return (
                        <TableRow key={m.id} data-engine={m.id}>
                          <TableCell>
                            <Link to={href.family(m.id)} className={CELL_LINK}>
                              {m.model}
                            </Link>
                            {date === null ? null : <CellNote className="@md/engine:hidden">{date}</CellNote>}
                          </TableCell>
                          <TableCell>
                            {/* a line breaks between the types, never inside a designator */}
                            <span className="font-mono text-note">
                              {typesParts(m.types).map((t, i, all) => (
                                <Fragment key={t}>
                                  <span className="whitespace-nowrap">{i < all.length - 1 ? `${t} ·` : t}</span>{" "}
                                </Fragment>
                              ))}
                            </span>
                          </TableCell>
                          <TableCell keyed className="@max-md/engine:hidden">
                            {date}
                          </TableCell>
                          <TableCell keyed>
                            <span className="tabular-nums">
                              {shared} of {items}
                            </span>
                          </TableCell>
                        </TableRow>
                      );
                    })}
                  </TableBody>
                </Table>
                {sameEngine.length > ENGINE_ROWS ? (
                  <p className="text-note text-muted-foreground">{sameEngine.length - ENGINE_ROWS} more</p>
                ) : null}
              </div>
            )}
          </Section>
        </div>
      </div>
    </Page>
  );
}
