// SPDX-License-Identifier: MPL-2.0
// An inventory item's page (`/hardware/<item>`): its fields, its processor, the product types that carry it (each
// opening in the side panel) and the other items of its kind.

import type { ReactNode } from "react";

import { buttonVariants } from "@ngfxe/ui-kit/components/button";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { ActionList, ActionRow, RowWords } from "@ngfxe/ui-kit/components/list";

import { int, strs } from "../../model/facts.ts";
import type { FieldDef } from "../../model/fields.ts";
import { carriersKey } from "../../model/keys.ts";
import { valueText } from "../../model/list.ts";
import { type Route, href } from "../../model/routes.ts";
import { cellOf } from "../../model/wire.ts";
import { count } from "../../model/words.ts";
import { useLookups, useResource } from "../../store/hooks.ts";
import { NotFound } from "../../shared/ui/NotFound.tsx";
import { Failed } from "../../shared/ui/Failed.tsx";
import { Link } from "../../shared/ui/Link.tsx";
import { Page } from "../../shared/ui/Page.tsx";
import { PageHead } from "../../shared/ui/PageHead.tsx";
import { Section } from "../../shared/ui/Section.tsx";
import { CRUMB_LINK, QUIET_LINK } from "../../shared/ui/links.ts";
import { WithPanel } from "../panel/index.ts";
import { EvidenceTag, FieldValueView, Photo, RichText } from "../parts/index.ts";
import { ProcessorBlock } from "./ProcessorBlock.tsx";

/** The fields an item's page shows, in order; the prose ones as text with its links. */
const ITEM_FIELDS = ["kind", "names", "part_numbers", "what", "note", "evidence", "source"];
const PROSE = new Set(["what", "note", "source"]);

export function ItemPage({ route }: { route: Extract<Route, { page: "item" }> }): ReactNode {
  const { id } = route;
  return (
    <WithPanel panel={route} hrefOf={(panel) => href.item(id, panel)}>
      <Item id={id} open={route.open} />
    </WithPanel>
  );
}

function Item({ id, open }: { id: string; open: string | null }): ReactNode {
  const lookups = useLookups();
  const item = lookups.itemById.get(id);
  const row = lookups.itemRowById.get(id);
  const carriers = useResource(item === undefined ? null : carriersKey(id));
  if (item === undefined || row === undefined) {
    return (
      <Page name="item">
        <PageHead title={id} />
        <NotFound
          title={`No inventory item is called ${id}`}
          to={href.hardware("items", { q: id })}
          way="Search the inventory"
        />
      </Page>
    );
  }
  const kind = lookups.kindById.get(item.kind);
  const generation = lookups.productCatalogue.get("generation");
  const kindTitle = kind?.title ?? item.kind;
  const fields = ITEM_FIELDS.map((f) => lookups.hardwareCatalogue.get(f)).filter((d): d is FieldDef => d !== undefined);
  const basis = new Map((carriers.value ?? []).map((c) => [c.id, c]));
  const products = item.products.map((p) => lookups.productById.get(p)).filter((p) => p !== undefined);
  const withFirmware = products.filter((p) => cellOf(p, "firmware") === true).length;
  const siblings = lookups.index.inventory.items.filter((i) => i.kind === item.kind && i.id !== item.id);

  return (
    <Page name="item">
      <div className="contents" data-testid="item" data-item={id}>
        <PageHead
          crumbs={[
            <Link key="list" to={href.hardware()} className={CRUMB_LINK}>
              Hardware
            </Link>,
            <Link key="kind" to={href.facet("hardware", "kind", item.kind)} className={CRUMB_LINK}>
              {kindTitle}
            </Link>,
          ]}
          title={item.name}
          note={<span className="font-mono">{item.id}</span>}
          actions={
            <Link
              to={href.facet("products", "hardware", item.id)}
              className={buttonVariants({ variant: "outline", size: "sm" })}
            >
              Its product types as a list
            </Link>
          }
        />

        <div className="flex flex-col gap-4">
          <KeyValueList>
            {fields.map((def) => {
              const value = cellOf(row, def.id);
              if (value === null || value === undefined || (Array.isArray(value) && value.length === 0)) return null;
              return (
                <KeyValue key={def.id} label={def.title}>
                  {def.id === "evidence" && typeof value === "string" ? (
                    <EvidenceTag evidence={value} />
                  ) : def.id === "kind" ? (
                    <Link to={href.facet("hardware", "kind", item.kind)} className={QUIET_LINK}>
                      {kindTitle}
                    </Link>
                  ) : typeof value === "string" && PROSE.has(def.id) ? (
                    <span className="text-pretty">
                      <RichText text={value} />
                    </span>
                  ) : (
                    <FieldValueView def={def} value={value} />
                  )}
                </KeyValue>
              );
            })}
          </KeyValueList>
          {item.processor !== undefined ? (
            <Section title="A part with a program of its own">
              <ProcessorBlock p={item.processor} />
            </Section>
          ) : null}
        </div>

        <Section
          title="Carried by"
          note={`${count(products.length, "product type")} · ${withFirmware} with firmware read`}
        >
          <div className="flex flex-col gap-3">
            {carriers.status === "error" ? (
              <Failed error={carriers.error} onRetry={carriers.retry}>
                What places each product type could not be read
              </Failed>
            ) : null}
            {products.length === 0 ? (
              <p className="text-body text-muted-foreground">None read.</p>
            ) : (
              <ActionList lead data-testid="carriers">
                {products.map((p) => {
                  const use = basis.get(p.id);
                  const lead = <Photo row={p} className="size-picture-row" />;
                  const info = (
                    <RowWords
                      title={
                        <Link to={href.product(p.id)} className={QUIET_LINK}>
                          {p.model} <span className="font-mono text-muted-foreground">{p.id}</span>
                        </Link>
                      }
                      meta={[
                        [
                          p.generation === null || generation === undefined
                            ? p.generation
                            : valueText(generation, p.generation),
                          p.family?.toUpperCase() ?? null,
                        ]
                          .filter((x) => x !== null)
                          .join(" · "),
                        strs(cellOf(p, "main_asic")).join(", "),
                        count(int(cellOf(p, "builds")) ?? 0, "build"),
                        use === undefined ? (
                          carriers.status === "loading" ? (
                            "…"
                          ) : null
                        ) : (
                          <span key="from" data-from={use.from.join(", ")}>
                            {use.basis}: {use.from.join(", ")}
                          </span>
                        ),
                      ]}
                    />
                  );
                  return (
                    <ActionRow
                      key={p.id}
                      data-row={p.id}
                      data-selected={open === p.id}
                      {...(open === p.id ? { "data-highlight": "" } : {})}
                      lead={lead}
                      info={info}
                    />
                  );
                })}
              </ActionList>
            )}
          </div>
        </Section>

        {siblings.length > 0 ? (
          <Section title={`Other ${kindTitle}`} note={count(siblings.length, "item")}>
            <ul className="grid grid-cols-1 gap-x-6 gap-y-1 text-body @2xl/page:grid-cols-2 @5xl/page:grid-cols-3">
              {siblings.map((s) => (
                <li key={s.id} className="flex min-w-0 items-baseline gap-2">
                  <Link to={href.item(s.id)} className={QUIET_LINK}>
                    <span className="truncate" title={s.name}>
                      {s.name}
                    </span>
                  </Link>
                  <span className="ml-auto shrink-0 text-note text-muted-foreground tabular-nums">
                    {s.products.length}
                  </span>
                </li>
              ))}
            </ul>
          </Section>
        ) : null}
      </div>
    </Page>
  );
}
