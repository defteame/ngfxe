// SPDX-License-Identifier: MPL-2.0
// The compare's rows for one part, under the columns' heads: a sticky key column whose cell says where a row differs,
// a group's heading row, and each column's value. Only the rows that differ show where asked. Scrolled across
// (`scrolled`), the key column's edge fades what slides under it.

import { TriangleAlertIcon } from "lucide-react";
import { Fragment, type ReactNode } from "react";

import { Caption } from "@ngfxe/ui-kit/components/form-row";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";

import type { Line, SpecValue } from "../../model/compareRows.ts";
import type { FieldDef } from "../../model/fields.ts";
import type { Fact, FieldValue } from "../../model/wire.ts";
import { EvidenceTag, FieldValueView, ItemLink, NotRecorded, RichText } from "../parts/index.ts";

/** A group of rows under its heading. */
export interface Group {
  title: string;
  lines: readonly CompareLine[];
}

/** A row of any part: the attribute the tests read it by (`spec`, `field`, `kind`, `cell`), and how its values read. */
export type CompareLine =
  | (Line<SpecValue | null> & { as: "spec" })
  | (Line<FieldValue | undefined> & { as: "field"; def: FieldDef })
  | (Line<string[]> & { as: "kind"; partial: string[] })
  | (Line<readonly Fact[] | null> & { as: "cell" });

const none = <NotRecorded />;
const reading = <span className="text-muted-foreground">…</span>;

function unknown(evidence = "[U]"): ReactNode {
  return (
    <span className="inline-flex flex-wrap items-baseline gap-1.5">
      <span className="text-muted-foreground">unknown</span> <EvidenceTag evidence={evidence} />
    </span>
  );
}

/** One column's value in a row. */
function Value({ line, i, self }: { line: CompareLine; i: number; self: string }): ReactNode {
  switch (line.as) {
    case "spec": {
      const v = line.values[i];
      if (v === null || v === undefined) return reading;
      if (!v.known) return line.key === "announced" || line.key === "released" ? none : unknown();
      return (
        <span className="flex flex-col gap-0.5">
          <span>
            <RichText text={v.text} self={self} />
          </span>
          {v.flagged || v.from !== null ? (
            <span className="flex flex-wrap gap-x-3">
              {v.flagged ? (
                <Caption tone="warning" icon={<TriangleAlertIcon />}>
                  Sources differ
                </Caption>
              ) : null}
              {v.from !== null ? <Caption>{v.from}&rsquo;s</Caption> : null}
            </span>
          ) : null}
        </span>
      );
    }
    case "field":
      return <FieldValueView def={line.def} value={line.values[i]} />;
    case "kind": {
      const items = line.values[i] ?? [];
      if (items.length === 0) return none;
      return (
        <span className="flex flex-col gap-0.5">
          {items.map((item) =>
            line.partial.includes(item) ? (
              <span key={item} data-partial="" className="font-strong">
                <ItemLink id={item} />
              </span>
            ) : (
              <span key={item} className="text-muted-foreground">
                <ItemLink id={item} />
              </span>
            ),
          )}
        </span>
      );
    }
    case "cell": {
      const statements = line.values[i];
      if (statements === null || statements === undefined) return reading;
      if (statements.length === 0) return none;
      return (
        <span className="flex flex-col gap-1.5">
          {statements.map((s, k) => (
            <span key={k} className="flex flex-wrap items-baseline gap-x-2">
              <span className="min-w-0">
                {s.value === null ? (
                  <span className="text-muted-foreground">unknown</span>
                ) : (
                  <RichText text={s.value} self={self} />
                )}
              </span>
              <EvidenceTag evidence={s.evidence} />
            </span>
          ))}
        </span>
      );
    }
  }
}

export function CompareTable({
  ids,
  groups,
  onlyDiffering,
  heads,
  scrolled = false,
}: {
  ids: readonly string[];
  groups: readonly Group[];
  onlyDiffering: boolean;
  /** The columns' heads, one a compared type. */
  heads: ReactNode;
  /** Scrolled across: the columns slide under the key column, whose edge fades them. */
  scrolled?: boolean;
}): ReactNode {
  const n = ids.length;
  // the key column's edge: a fade of the page's ground over what slides under it, while scrolled
  const fade =
    "after:pointer-events-none after:absolute after:inset-y-0 after:left-full after:w-6 after:bg-linear-to-r after:from-background after:to-transparent after:opacity-0 group-data-[scrolled]/compare:after:opacity-100";
  const key = `sticky left-0 z-(--z-base) border-r bg-background px-pad py-1.5 text-left align-top font-normal ${fade}`;
  return (
    <table
      className="group/compare w-full table-fixed border-separate border-spacing-0 text-body"
      data-testid="compare-table"
      data-scrolled={scrolled ? "" : undefined}
    >
      <colgroup>
        <col className="w-32 @3xl/page:w-44" />
        {ids.map((id) => (
          <col key={id} className="w-56 @3xl/page:w-68" />
        ))}
      </colgroup>
      <thead>
        <tr data-heads="">
          <th className={`sticky top-0 left-0 z-(--z-chrome) border-r border-b bg-background ${fade}`}>
            <span className="sr-only">Row</span>
          </th>
          {heads}
        </tr>
      </thead>
      <tbody>
        {groups.map((group) => {
          const shown = group.lines.filter((l) => !onlyDiffering || l.differs);
          return shown.length === 0 ? null : (
            <Fragment key={group.title}>
              <tr>
                <th colSpan={n + 1} className="border-b px-pad pt-4 pb-1 text-left font-normal">
                  <SectionLabel asChild>
                    <span className="sticky left-(--spacing-pad)">{group.title}</span>
                  </SectionLabel>
                </th>
              </tr>
              {shown.map((line) => (
                <tr
                  key={line.key}
                  {...{ [`data-${line.as}`]: line.key }}
                  data-differs={line.differs}
                  className="align-top [&>*]:border-b"
                >
                  <th scope="row" className={key}>
                    <span className="flex flex-col gap-0.5">
                      <span>{line.title}</span>
                      {line.differs ? <Caption icon="≠">Differs</Caption> : null}
                    </span>
                  </th>
                  {ids.map((id, i) => (
                    <td
                      key={id}
                      className="px-3 py-1.5"
                      {...(line.as === "spec" && line.values[i]?.flagged === true ? { "data-flagged": "" } : {})}
                      {...(line.as === "spec" && (line.values[i]?.from ?? null) !== null
                        ? { "data-from": line.values[i]?.from ?? "" }
                        : {})}
                    >
                      <Value line={line} i={i} self={id} />
                    </td>
                  ))}
                </tr>
              ))}
            </Fragment>
          );
        })}
      </tbody>
    </table>
  );
}
