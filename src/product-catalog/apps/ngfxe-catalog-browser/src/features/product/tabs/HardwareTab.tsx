// SPDX-License-Identifier: MPL-2.0
// A product type's Hardware tab: its family and nodes, then the hardware list against the inventory, kind by kind.

import { Fragment, type ReactNode } from "react";

import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import {
  CellNote,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@ngfxe/ui-kit/components/table";

import { maps, strs, text } from "../../../model/facts.ts";
import type { Basis } from "../../../model/generated/schema.ts";
import { href } from "../../../model/routes.ts";
import { type ProductDetail, type ProductRow, cellOf } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { useLookups } from "../../../store/hooks.ts";
import { Link } from "../../../shared/ui/Link.tsx";
import { Section } from "../../../shared/ui/Section.tsx";
import { QUIET_LINK } from "../../../shared/ui/links.ts";

/** The columns a narrow page leaves out: their words go under the item instead. */
const WIDE = "hidden @xl/page:table-cell";
const NARROW = "@xl/page:hidden";

/** What placed an item on the list, in words. */
const BASIS: Readonly<Record<string, string>> = {
  documents: "the documents",
  firmware: "the firmware's builds",
  both: "the documents and the firmware",
  "prior-work": "prior work, where no document sizes it",
} satisfies Record<Basis, string>;

export function HardwareTab({ detail, row }: { detail: ProductDetail; row: ProductRow }): ReactNode {
  const lookups = useLookups();
  const uses = maps(detail.facts?.hardware);
  const { inventory } = lookups.index;
  const family = inventory.families.find((f) => f.id === row.family && f.generation === row.generation);
  const nodes = strs(cellOf(row, "nodes"))
    .map((id) => inventory.nodes.find((n) => n.id === id))
    .filter((n) => n !== undefined)
    .filter((n) => n.id !== row.family);
  const byKind = inventory.kinds
    .map((kind) => ({ kind, uses: uses.filter((u) => lookups.itemById.get(text(u.item))?.kind === kind.id) }))
    .filter((k) => k.uses.length > 0);
  const strangers = uses.filter((u) => !lookups.itemById.has(text(u.item)));
  const summary = (name: string, what: string, from: string) => (
    <TableRow key={from + name}>
      <TableCell>
        {name}
        <CellNote>{what}</CellNote>
        <CellNote className={NARROW}>
          its summary · <span className="font-mono">{from}</span>
        </CellNote>
      </TableCell>
      <TableCell className={WIDE}>
        <span className="text-muted-foreground">its summary</span>
      </TableCell>
      <TableCell className={WIDE}>
        <span className="font-mono text-note">{from}</span>
      </TableCell>
    </TableRow>
  );
  return (
    <Section title="What it carries" note={`${count(uses.length, "inventory item")}, read from its cells`}>
      {uses.length === 0 && family === undefined ? (
        <p className="text-body text-muted-foreground">None read yet.</p>
      ) : (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Item</TableHead>
              <TableHead className={WIDE}>Placed by</TableHead>
              <TableHead className={WIDE}>Read from</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {family !== undefined ? summary(`The ${family.name} family`, "family", "summary.family") : null}
            {nodes.map((n) => summary(n.name, `${n.role} node`, "summary.nodes"))}
            {byKind.map(({ kind, uses: of }) => (
              <Fragment key={kind.id}>
                <TableRow data-kind={kind.id}>
                  <TableCell colSpan={3}>
                    <SectionLabel asChild>
                      <Link to={href.facet("hardware", "kind", kind.id)} className={QUIET_LINK}>
                        {kind.title}
                      </Link>
                    </SectionLabel>
                  </TableCell>
                </TableRow>
                {of.map((u) => {
                  const item = lookups.itemById.get(text(u.item));
                  if (item === undefined) return null;
                  return (
                    <TableRow key={item.id} data-item={item.id}>
                      <TableCell>
                        <Link to={href.item(item.id)} className={QUIET_LINK}>
                          {item.name}
                        </Link>
                        <CellNote>
                          <span className="font-mono">{item.id}</span>
                        </CellNote>
                        <CellNote className={NARROW}>
                          {BASIS[text(u.basis)] ?? text(u.basis)} ·{" "}
                          <span className="font-mono">{strs(u.from).join(", ")}</span>
                        </CellNote>
                      </TableCell>
                      <TableCell className={WIDE}>{BASIS[text(u.basis)] ?? text(u.basis)}</TableCell>
                      <TableCell className={WIDE}>
                        {strs(u.from).map((cell) => (
                          <span key={cell} className="block font-mono text-note">
                            {cell}
                          </span>
                        ))}
                      </TableCell>
                    </TableRow>
                  );
                })}
              </Fragment>
            ))}
            {strangers.map((u) => (
              <TableRow key={text(u.item)}>
                <TableCell>
                  <span className="font-mono text-note">{text(u.item)}</span>
                  <CellNote className={NARROW}>
                    <span className="text-warning">Not an item of the inventory</span>
                  </CellNote>
                </TableCell>
                <TableCell colSpan={2} className={WIDE}>
                  <span className="text-warning">Not an item of the inventory</span>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </Section>
  );
}
