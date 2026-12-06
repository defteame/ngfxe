// SPDX-License-Identifier: MPL-2.0
// A product type's Builds tab: its builds, found and sorted by their heads, each unfolding to its files; then the
// record's counts in the library.

import { ArrowDownIcon, ArrowUpIcon } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";

import { Input } from "@ngfxe/ui-kit/components/form";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Table, TableBody, TableHead, TableHeader, TableRow } from "@ngfxe/ui-kit/components/table";
import { cn } from "@ngfxe/ui-kit/utils";

import { buildDate, comparePartialDates } from "../../../model/dates.ts";
import { int, maps, text } from "../../../model/facts.ts";
import { natural } from "../../../model/sort.ts";
import type { ProductDetail, YamlMap } from "../../../model/wire.ts";
import { count } from "../../../model/words.ts";
import { Section } from "../../../shared/ui/Section.tsx";
import { BuildRow } from "./BuildRow.tsx";
import { LibraryTable } from "./LibraryTable.tsx";

type BuildSort = "version" | "date" | "decrypt" | "packages";
type Sort = { by: BuildSort; desc: boolean } | null;

/** The builds that hold `needle` anywhere, in `sort`'s order; one with no version or date last either way. */
function sorted(all: readonly YamlMap[], needle: string, sort: Sort): YamlMap[] {
  const list = needle === "" ? [...all] : all.filter((b) => JSON.stringify(b).toLowerCase().includes(needle));
  if (sort === null) return list;
  const key = (b: YamlMap): string | number => {
    if (sort.by === "date") return buildDate(text(b.date)) ?? "";
    if (sort.by === "packages") return maps(b.packages).length;
    return text(b[sort.by]);
  };
  return list.sort((x, y) => {
    const a = key(x);
    const b = key(y);
    if (a === "" || b === "") return a === b ? 0 : a === "" ? 1 : -1;
    const c =
      typeof a === "number" && typeof b === "number"
        ? a - b
        : sort.by === "date"
          ? comparePartialDates(String(a), String(b))
          : natural(String(a), String(b));
    return sort.desc ? -c : c;
  });
}

export function BuildsTab({ detail }: { detail: ProductDetail }): ReactNode {
  const doc = detail.builds;
  const [find, setFind] = useState("");
  const [sort, setSort] = useState<Sort>(null);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const all = useMemo(() => maps(doc?.builds), [doc]);
  const shown = useMemo(() => sorted(all, find.trim().toLowerCase(), sort), [all, find, sort]);

  if (doc === null)
    return (
      <p className="text-body text-muted-foreground">Its builds.yaml could not be read: the Problems page says why.</p>
    );
  const head = (by: BuildSort, title: string) => (
    <TableHead keyed aria-sort={sort?.by === by ? (sort.desc ? "descending" : "ascending") : "none"}>
      <button
        type="button"
        onClick={() => setSort((s) => (s?.by !== by ? { by, desc: false } : s.desc ? null : { by, desc: true }))}
        className={cn(
          interactive({ focus: "apart", icon: "xs" }),
          "relative inline-flex items-center gap-1 rounded-sm after:absolute after:-inset-(--spacing-hit-text) hover:text-foreground",
          sort?.by === by && "text-foreground",
        )}
      >
        {title}
        {sort?.by === by ? sort.desc ? <ArrowDownIcon aria-hidden="true" /> : <ArrowUpIcon aria-hidden="true" /> : null}
      </button>
    </TableHead>
  );
  const census = int(doc.census_packages);
  return (
    <div className="flex flex-col gap-page-gap">
      <Section
        title="Builds"
        note={`Census: ${text(doc.census)}${census !== null ? ` · ${count(census, "package")} carry a build` : ""}. A build is a distinct plaintext, named by its SHA-256.`}
      >
        {all.length === 0 ? (
          <p className="text-body text-muted-foreground">The census read no build of this product type.</p>
        ) : (
          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
              <Input
                aria-label="Find a build"
                placeholder="Find a version, a date, a file, a digest"
                value={find}
                onChange={(e) => setFind(e.target.value)}
                className="max-w-md"
              />
              <span className="text-note text-muted-foreground tabular-nums">
                {shown.length === all.length
                  ? count(all.length, "build")
                  : `${shown.length} of ${count(all.length, "build")}`}
              </span>
            </div>
            <Table data-testid="builds">
              <TableHeader>
                <TableRow>
                  <TableHead keyed>
                    <span className="sr-only">Unfold</span>
                  </TableHead>
                  {head("version", "Version")}
                  {head("date", "Date")}
                  {head("decrypt", "Decrypt")}
                  <TableHead>Serves</TableHead>
                  <TableHead>ASIC ids</TableHead>
                  <TableHead keyed>Images</TableHead>
                  <TableHead keyed>DSP</TableHead>
                  {head("packages", "Packages")}
                  <TableHead keyed>Build</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {shown.map((b) => {
                  const id = text(b.build);
                  return (
                    <BuildRow
                      key={id}
                      build={b}
                      self={detail.id}
                      open={open.has(id)}
                      onToggle={() =>
                        setOpen((before) => {
                          const next = new Set(before);
                          if (!next.delete(id)) next.add(id);
                          return next;
                        })
                      }
                    />
                  );
                })}
              </TableBody>
            </Table>
          </div>
        )}
      </Section>
      <LibraryTable doc={doc} />
    </div>
  );
}
