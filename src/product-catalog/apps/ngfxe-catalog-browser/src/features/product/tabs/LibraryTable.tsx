// SPDX-License-Identifier: MPL-2.0
// The record's counts of a product type's builds in the library, a row per spelling and per library; its locked
// shelves and the flash ids its builds' drivers list. A narrow page keeps the row and its type, the rest under the type.

import type { ReactNode } from "react";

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

import { int, maps, str, strs, text } from "../../../model/facts.ts";
import type { Yaml, YamlMap } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { Section } from "../../../shared/ui/Section.tsx";

/** The columns a narrow page leaves out. */
const WIDE = "hidden @2xl/page:table-cell";
const NARROW = "@2xl/page:hidden";
/** The type's column on a narrow page: as wide as the page lets it, its notes wrapped. */
const TYPE = "@max-2xl/page:w-auto @max-2xl/page:whitespace-normal";

export function LibraryTable({ doc }: { doc: YamlMap }): ReactNode {
  const library = maps(doc.library);
  const shelves = strs(doc.locked_shelves);
  const flashIds = strs(doc.flash_ids);
  const num = (v: Yaml | undefined) => (int(v) === null ? null : <span className="tabular-nums">{int(v)}</span>);
  const mono = (v: string | null) =>
    v === null ? null : <span className="font-mono text-note whitespace-nowrap">{v}</span>;
  /** A row's counts and versions in words, for a narrow page. */
  const counts = (l: YamlMap) => {
    const packages = int(l.packages);
    const versions = int(l.mcu_sw_versions);
    const first = str(l.first_version);
    const last = str(l.last_version);
    return [
      packages === null ? null : count(packages, "package"),
      versions === null ? null : count(versions, "MCU SW version"),
      first === null ? null : last === null || last === first ? first : `${first} to ${last}`,
    ]
      .filter((x) => x !== null)
      .join(" · ");
  };
  return (
    <Section title="In the library" note="The record's counts, a row per spelling and per library">
      <div className="flex flex-col gap-3">
        <Table>
          <TableHeader>
            <TableRow>
              {["Row", "Type", "Packages", "MCU SW versions", "First", "Last", "Source"].map((h, i) => (
                <TableHead key={h} keyed className={i === 0 ? undefined : i === 1 ? TYPE : WIDE}>
                  {h}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            {library.map((l, i) => (
              <TableRow key={i}>
                <TableCell>{num(l.row)}</TableCell>
                <TableCell keyed className={TYPE}>
                  {mono(str(l.designator))}
                  {counts(l) === "" ? null : <CellNote className={NARROW}>{counts(l)}</CellNote>}
                  {text(l.source) === "" ? null : <CellNote className={NARROW}>{text(l.source)}</CellNote>}
                </TableCell>
                <TableCell className={WIDE}>{num(l.packages)}</TableCell>
                <TableCell className={WIDE}>{num(l.mcu_sw_versions)}</TableCell>
                <TableCell keyed className={WIDE}>
                  {mono(str(l.first_version))}
                </TableCell>
                <TableCell keyed className={WIDE}>
                  {mono(str(l.last_version))}
                </TableCell>
                <TableCell className={WIDE}>
                  <span className="text-note text-muted-foreground">{text(l.source)}</span>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
        {shelves.length + flashIds.length > 0 ? (
          <KeyValueList>
            {shelves.length > 0 ? <KeyValue label="Locked shelves">{shelves.join("; ")}</KeyValue> : null}
            {flashIds.length > 0 ? (
              <KeyValue label="Flash ids its drivers list" mono>
                {flashIds.join("  ")}
              </KeyValue>
            ) : null}
          </KeyValueList>
        ) : null}
      </div>
    </Section>
  );
}
