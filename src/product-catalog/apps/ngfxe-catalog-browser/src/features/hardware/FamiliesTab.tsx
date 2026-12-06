// SPDX-License-Identifier: MPL-2.0
// The inventory's families of main ASICs and its processor nodes, each with the product types counted, a link to
// their list.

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
import { Section } from "../../shared/ui/Section.tsx";
import { LINK } from "../../shared/ui/links.ts";
import { CountLink } from "./CountLink.tsx";
import { ProcessorBlock } from "./ProcessorBlock.tsx";

export function FamiliesTab(): ReactNode {
  const lookups = useLookups();
  const { inventory } = lookups.index;
  return (
    <div className="flex flex-col gap-page-gap">
      <Section title="Families" note="The families of main ASICs, by generation">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Family</TableHead>
              <TableHead keyed>Generation</TableHead>
              <TableHead>What</TableHead>
              <TableHead keyed>Product types</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {inventory.families.map((f) => (
              <TableRow key={`${f.generation}/${f.id}`} data-family={f.id}>
                <TableCell>
                  <span className="font-strong">{f.name}</span>
                  <CellNote>
                    <span className="font-mono">{f.id}</span>
                  </CellNote>
                  {f.page === null ? null : (
                    <a
                      href={href.file(f.page)}
                      target="_blank"
                      rel="noreferrer noopener"
                      className={LINK}
                      data-testid={`family-page-${f.id}`}
                    >
                      <span className="text-note">Its page</span>
                    </a>
                  )}
                </TableCell>
                <TableCell keyed>{f.generation}</TableCell>
                <TableCell>{f.what}</TableCell>
                <TableCell keyed>
                  <CountLink
                    n={lookups.products.filter((p) => p.family === f.id && p.generation === f.generation).length}
                    to={href.facet("products", "family", f.id)}
                  />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Section>
      <Section title="Nodes" note="The processor nodes a board is made of, named for the SoC line or the part">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Node</TableHead>
              <TableHead keyed>Role</TableHead>
              <TableHead>What</TableHead>
              <TableHead keyed>Product types</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {inventory.nodes.map((n) => (
              <TableRow key={n.id} data-node={n.id}>
                <TableCell>
                  <span className="font-strong">{n.name}</span>
                  <CellNote>
                    <span className="font-mono">{n.id}</span>
                  </CellNote>
                </TableCell>
                <TableCell keyed>{n.role}</TableCell>
                <TableCell>
                  {n.what}
                  {n.processor !== undefined ? (
                    <div className="mt-1.5 text-note">
                      <ProcessorBlock p={n.processor} />
                    </div>
                  ) : null}
                </TableCell>
                <TableCell keyed>
                  <CountLink
                    n={lookups.products.filter((p) => strs(cellOf(p, "nodes")).includes(n.id)).length}
                    to={href.facet("products", "nodes", n.id)}
                  />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Section>
    </div>
  );
}
