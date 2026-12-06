// SPDX-License-Identifier: MPL-2.0
// The inventory's kinds: each with its items and the product types that carry one, each count a link to its list.

import type { ReactNode } from "react";

import {
  CellNote,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@ngfxe/ui-kit/components/table";

import { strs } from "../../model/facts.ts";
import { href } from "../../model/routes.ts";
import { cellOf } from "../../model/wire.ts";
import { useLookups } from "../../store/hooks.ts";
import { CountLink } from "./CountLink.tsx";

export function KindsTab(): ReactNode {
  const lookups = useLookups();
  const { inventory } = lookups.index;
  return (
    <Table>
      <TableHeader>
        <TableRow>
          <TableHead>Kind</TableHead>
          <TableHead keyed>Items</TableHead>
          <TableHead keyed>Product types</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {inventory.kinds.map((k) => (
          <TableRow key={k.id} data-kind={k.id}>
            <TableCell>
              <span className="font-strong">{k.title}</span>
              <CellNote>
                <span className="font-mono">{k.id}</span>
              </CellNote>
            </TableCell>
            <TableCell keyed>
              <CountLink
                n={inventory.items.filter((i) => i.kind === k.id).length}
                to={href.facet("hardware", "kind", k.id)}
              />
            </TableCell>
            <TableCell keyed>
              <CountLink
                n={lookups.products.filter((p) => strs(cellOf(p, "kinds")).includes(k.id)).length}
                to={href.facet("products", "kinds", k.id)}
              />
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}
