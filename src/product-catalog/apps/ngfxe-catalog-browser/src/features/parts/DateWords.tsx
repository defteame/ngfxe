// SPDX-License-Identifier: MPL-2.0
// A product type's date at its own precision, with its basis.

import type { ReactNode } from "react";

import { formatPartialDate } from "../../model/dates.ts";
import { str } from "../../model/facts.ts";
import { type Row, cellOf } from "../../model/wire.ts";

/** A product type's date at its own precision, with its basis unless it is the release ("announced Q3 2003"). */
export function dateWords(row: Row): string {
  const date = str(cellOf(row, "date"));
  if (date === null) return "";
  const basis = str(cellOf(row, "date_basis"));
  const words = formatPartialDate(date);
  return basis === "released" || basis === null ? words : `${basis} ${words}`;
}

export function DateWords({ row, className }: { row: Row; className?: string }): ReactNode {
  const date = str(cellOf(row, "date"));
  if (date === null) return null;
  const basis = str(cellOf(row, "date_basis"));
  return (
    <span className={className ?? "truncate tabular-nums"} title={dateWords(row)} data-date={date}>
      {basis !== "released" && basis !== null ? <span className="text-muted-foreground">{basis} </span> : null}
      {formatPartialDate(date)}
    </span>
  );
}
