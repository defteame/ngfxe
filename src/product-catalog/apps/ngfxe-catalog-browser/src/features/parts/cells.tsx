// SPDX-License-Identifier: MPL-2.0
// How each kind of field reads in a table cell (one line, the whole text on hover; a value not recorded, blank), and a
// value as plain text. A page's or the compare's rows show it whole (`FieldValueView.tsx`).

import { CheckIcon, MinusIcon } from "lucide-react";
import type { ReactNode } from "react";

import type { FieldDef } from "../../model/fields.ts";
import { valueText } from "../../model/list.ts";
import { str } from "../../model/facts.ts";
import { type Fact, type Row, cellOf } from "../../model/wire.ts";
import { DateWords } from "./DateWords.tsx";
import { EvidenceTag } from "./EvidenceTag.tsx";

/** A fact cell's statements as plain text. */
export function statementsText(statements: readonly Fact[] | undefined): string {
  return (statements ?? []).map((s) => s.value ?? "unknown").join(" · ");
}

/** A table cell for a row's field. `statements` are the row's, for a fact cell's column. */
export function FieldCell({
  def,
  row,
  statements,
  column,
}: {
  def: FieldDef;
  row: Row;
  statements?: Fact[];
  /** A fact cell's column: on its way it shows an ellipsis; failed, nothing (a callout says why). */
  column?: "ready" | "loading" | "failed";
}): ReactNode {
  if (def.lazy === true) {
    if (column === "loading") return <span className="text-muted-foreground">…</span>;
    if (column === "failed") return null;
    const first = statements?.[0];
    if (first === undefined) return null;
    return (
      <span className="flex min-w-0 items-center gap-1.5" title={statementsText(statements)}>
        <span className={first.value === null ? "truncate text-muted-foreground" : "truncate"}>
          {first.value ?? "unknown"}
        </span>
        {(statements?.length ?? 0) > 1 ? (
          <span className="shrink-0 text-micro text-muted-foreground">+{(statements?.length ?? 1) - 1}</span>
        ) : null}
        <EvidenceTag evidence={first.evidence} />
      </span>
    );
  }
  const value = cellOf(row, def.id);
  if (typeof value === "boolean") {
    return value ? (
      <CheckIcon aria-label="yes" className="size-icon-sm text-success" />
    ) : (
      <MinusIcon aria-label="no" className="size-icon-sm text-muted-foreground" />
    );
  }
  const text = valueText(def, value);
  if (text === "") return null;
  if (def.id === "date") return <DateWords row={row} />;
  const basis = def.id === "year" ? str(cellOf(row, "year_basis")) : null;
  if (basis !== null) {
    return (
      <span className="truncate" title={`${text}: the year of the ${basis}`}>
        {text}
      </span>
    );
  }
  return (
    <span className="truncate" title={text}>
      {text}
    </span>
  );
}
