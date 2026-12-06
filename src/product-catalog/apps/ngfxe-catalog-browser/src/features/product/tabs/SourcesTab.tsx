// SPDX-License-Identifier: MPL-2.0
// A product type's Sources tab: what its account and specification cite, the documents read, the record's rows it
// merges, and its folder.

import type { ReactNode } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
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

import type { Phone } from "../../../model/account.ts";
import { int, map, maps, scalarText, str, strs, text } from "../../../model/facts.ts";
import type { ProductDetail, YamlMap } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { Section } from "../../../shared/ui/Section.tsx";
import { RichText } from "../../parts/index.ts";
import type { Cite } from "../Markers.tsx";
import { FolderFiles } from "./FolderFiles.tsx";
import { WebSources } from "./WebSources.tsx";

/** The record's columns a merged row shows: its key, its title, whether it is a literal. */
const RECORD: [key: string, title: string, mono?: boolean][] = [
  ["row", "Row"],
  ["designator", "Type", true],
  ["family", "Family"],
  ["model", "Model"],
  ["network", "Network"],
  ["main_asic", "Main ASIC"],
  ["companion", "Companion"],
  ["packages", "Packages"],
  ["mcu_sw_versions", "MCU SW versions"],
  ["first_version", "First", true],
  ["last_version", "Last", true],
];

/** The columns besides the row and its type, which a narrow page leaves out: their words go under the type instead. */
const WIDE = "hidden @4xl/page:table-cell";
const NARROW = "@4xl/page:hidden";

/** A record's value as words; an empty one as null. */
function wordsOf(row: YamlMap, key: string): string | null {
  const v = row[key];
  if (v === null || v === undefined) return null;
  const words = Array.isArray(v) ? strs(v).join(", ") : scalarText(v);
  return words === "" ? null : words;
}

/** A merged row's other columns in a line each, for a narrow page: what it is, then its counts and versions. */
function RecordNotes({ row }: { row: YamlMap }): ReactNode {
  const what = ["family", "model", "network", "main_asic", "companion"].map((k) => wordsOf(row, k));
  const packages = int(row.packages);
  const versions = int(row.mcu_sw_versions);
  const first = wordsOf(row, "first_version");
  const last = wordsOf(row, "last_version");
  const counts = [
    packages === null ? null : count(packages, "package"),
    versions === null ? null : count(versions, "MCU SW version"),
    first === null ? null : last === null || last === first ? first : `${first} to ${last}`,
  ];
  return [what, counts].map((line, i) => {
    const shown = line.filter((x) => x !== null);
    return shown.length === 0 ? null : (
      <CellNote key={i} className={NARROW}>
        {shown.join(" · ")}
      </CellNote>
    );
  });
}

export function SourcesTab({
  detail,
  phone,
  focus,
  cite,
}: {
  detail: ProductDetail;
  phone: Phone;
  focus: string | null;
  cite: Cite;
}): ReactNode {
  const sources = map(detail.facts?.sources);
  const readings = strs(sources.readings);
  const documents = strs(sources.documents);
  const record = maps(sources.record);
  const none = <span className="text-muted-foreground">None</span>;
  return (
    <div className="flex flex-col gap-page-gap">
      <WebSources phone={phone} self={detail.id} focus={focus} cite={cite} />
      <Section title="Documents">
        <div className="flex flex-col gap-4">
          <KeyValueList>
            <KeyValue label="Readings">
              {readings.length === 0 ? (
                none
              ) : (
                <span className="flex flex-wrap gap-1">
                  {readings.map((l) => (
                    <Badge key={l} variant="outline">
                      <span className="font-mono">{l}</span>
                    </Badge>
                  ))}
                </span>
              )}
            </KeyValue>
            <KeyValue label="Documents">
              {documents.length === 0 ? (
                none
              ) : (
                <span className="flex min-w-0 flex-col gap-1 break-words">
                  {documents.map((d, i) => (
                    <span key={i}>
                      <RichText text={d} self={detail.id} />
                    </span>
                  ))}
                </span>
              )}
            </KeyValue>
            <KeyValue label="State">
              {str(sources.documents_status) === null ? (
                none
              ) : (
                <RichText text={text(sources.documents_status)} self={detail.id} />
              )}
            </KeyValue>
          </KeyValueList>
          {record.length > 0 ? (
            <Table aria-label="The record's rows this product type merges">
              <TableHeader>
                <TableRow>
                  {RECORD.map(([key, title]) => (
                    <TableHead key={key} keyed className={key === "row" || key === "designator" ? undefined : WIDE}>
                      {title}
                    </TableHead>
                  ))}
                </TableRow>
              </TableHeader>
              <TableBody>
                {record.map((row, i) => (
                  <TableRow key={i}>
                    {RECORD.map(([key, , mono]) => {
                      const v = row[key];
                      const words = Array.isArray(v) ? strs(v).join(", ") : scalarText(v);
                      return (
                        <TableCell key={key} className={key === "row" || key === "designator" ? undefined : WIDE}>
                          {v === null || v === undefined ? null : (
                            <span className={mono === true ? "font-mono text-note whitespace-nowrap" : undefined}>
                              {words}
                            </span>
                          )}
                          {key === "designator" ? <RecordNotes row={row} /> : null}
                        </TableCell>
                      );
                    })}
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          ) : null}
        </div>
      </Section>
      <FolderFiles detail={detail} />
    </div>
  );
}
