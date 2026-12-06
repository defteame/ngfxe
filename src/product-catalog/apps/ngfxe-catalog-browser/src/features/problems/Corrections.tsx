// SPDX-License-Identifier: MPL-2.0
// One list of `corrections.yaml` as a table: a column for each key its rows hold. A narrow page keeps the first
// column and lists the others under it.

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

import { scalarText } from "../../model/facts.ts";
import { humanize } from "../../model/fields.ts";
import type { Yaml, YamlMap } from "../../model/wire.ts";
import { Section } from "../../shared/ui/Section.tsx";
import { EvidenceTag, RichText } from "../parts/index.ts";

const LISTS: Record<string, [title: string, about: string]> = {
  not_products: ["Not product types", "Designators of the record that are not product types"],
  documents_only: ["In the documents only", "Product types the documents cover and no image of the library names"],
  other_platforms: ["Other platforms on the shelves", "Packages in the library with no build of a generation here"],
  locked_shelves: ["Locked shelves", "The shelves whose packages the census could not open"],
  family_corrections: ["Family-level corrections", "Corrections that belong to a family, not to one product"],
};

/** The keys whose values are literals. */
const LITERAL = new Set(["designator", "shelf"]);
/** The keys whose values are short, never wrapped. */
const KEYED = new Set([...LITERAL, "record_row", "packages", "evidence"]);
/** The columns after the first, which a narrow page lists under it. */
const WIDE = "hidden @xl/page:table-cell";
const NARROW = "@xl/page:hidden";
/** The first column on a narrow page: as wide as the page lets it, its notes wrapped. */
const FIRST = "@max-xl/page:w-auto @max-xl/page:whitespace-normal";

/** A value as its cell shows it; an empty one as nothing. */
function Value({ k, v }: { k: string; v: Yaml | undefined }): ReactNode {
  if (v === null || v === undefined) return null;
  if (k === "evidence" && typeof v === "string") return <EvidenceTag evidence={v} />;
  return (
    <span className={LITERAL.has(k) ? "font-mono text-note whitespace-nowrap" : undefined}>
      <RichText text={Array.isArray(v) ? v.filter((x) => typeof x === "string").join(", ") : scalarText(v)} />
    </span>
  );
}

export function Corrections({ name, rows }: { name: string; rows: readonly YamlMap[] }): ReactNode {
  const [title, about] = LISTS[name] ?? [humanize(name), undefined];
  const keys = [...new Set(rows.flatMap((r) => Object.keys(r)))];
  return (
    <Section title={`Corrections: ${title}`} note={about} data-corrections={name}>
      {rows.length === 0 ? (
        <p className="text-body text-muted-foreground">None.</p>
      ) : (
        <Table>
          <TableHeader>
            <TableRow>
              {keys.map((k, j) => (
                <TableHead key={k} keyed={KEYED.has(k)} className={j === 0 ? FIRST : WIDE}>
                  {humanize(k)}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.map((r, i) => (
              <TableRow key={i}>
                {keys.map((k, j) => (
                  <TableCell key={k} keyed={KEYED.has(k)} className={j === 0 ? FIRST : WIDE}>
                    <Value k={k} v={r[k]} />
                    {j === 0
                      ? keys.slice(1).map((other) =>
                          r[other] === null || r[other] === undefined ? null : (
                            <CellNote key={other} className={NARROW}>
                              {humanize(other)}: <Value k={other} v={r[other]} />
                            </CellNote>
                          ),
                        )
                      : null}
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </Section>
  );
}
