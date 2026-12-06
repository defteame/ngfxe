// SPDX-License-Identifier: MPL-2.0
// Partial dates: a date only as precise as its source, a day (`2003-06-17`), month (`2003-06`), quarter (`2003-Q2`)
// or year (`2003`). The catalog writes `announced` and `released` this way; a build's date is a day.
//
// A partial date is a span of days: `2003-Q2` is 1 April to 30 June 2003. It **sorts by its first day**, is **shown
// at its own precision** ("Q2 2003", never an invented day) and is **compared as a span** ([[dateHolds]]).

/** How precise a date is. */
export type Precision = "year" | "quarter" | "month" | "day";

export interface PartialDate {
  precision: Precision;
  year: number;
  /** 1 to 4; null for a year alone. */
  quarter: number | null;
  /** 1 to 12, for a month or a day. */
  month: number | null;
  /** 1 to 31, for a day. */
  day: number | null;
  /** The first day and the day after the last, as days since 1970-01-01 (UTC). */
  start: number;
  end: number;
}

const DAY_MS = 86_400_000;
const FORMS = /^(\d{4})(?:-(?:Q([1-4])|(\d{2})(?:-(\d{2}))?))?$/;

function days(year: number, month: number, day: number): number {
  return Math.round(Date.UTC(year, month - 1, day) / DAY_MS);
}

/** Parses `2003`, `2003-Q2`, `2003-06` or `2003-06-17`; null for anything else, such as month 13 or 31 June. */
export function parsePartialDate(text: string): PartialDate | null {
  const m = FORMS.exec(text.trim());
  if (m === null) return null;
  const year = Number(m[1]);
  if (m[2] !== undefined) {
    const quarter = Number(m[2]);
    const first = (quarter - 1) * 3 + 1;
    return {
      precision: "quarter",
      year,
      quarter,
      month: null,
      day: null,
      start: days(year, first, 1),
      end: days(year, first + 3, 1),
    };
  }
  if (m[3] === undefined) {
    return {
      precision: "year",
      year,
      quarter: null,
      month: null,
      day: null,
      start: days(year, 1, 1),
      end: days(year + 1, 1, 1),
    };
  }
  const month = Number(m[3]);
  if (month < 1 || month > 12) return null;
  const quarter = Math.floor((month - 1) / 3) + 1;
  if (m[4] === undefined) {
    return {
      precision: "month",
      year,
      quarter,
      month,
      day: null,
      start: days(year, month, 1),
      end: days(year, month + 1, 1),
    };
  }
  const day = Number(m[4]);
  const start = days(year, month, day);
  // reject a day the month lacks, which Date.UTC rolls into the next month
  const back = new Date(start * DAY_MS);
  if (day < 1 || back.getUTCMonth() !== month - 1) return null;
  return { precision: "day", year, quarter, month, day, start, end: start + 1 };
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** A partial date formatted at its own precision: `2003`, `Q2 2003`, `Jun 2003`, `17 Jun 2003`; other text as is. */
export function formatPartialDate(text: string): string {
  const d = parsePartialDate(text);
  if (d === null) return text;
  switch (d.precision) {
    case "year":
      return String(d.year);
    case "quarter":
      return `Q${d.quarter ?? 0} ${d.year}`;
    case "month":
      return `${MONTHS[(d.month ?? 1) - 1] ?? ""} ${d.year}`;
    case "day":
      return `${d.day ?? 0} ${MONTHS[(d.month ?? 1) - 1] ?? ""} ${d.year}`;
  }
}

/** The year of a partial date, or null. */
export function yearOf(text: string | null): number | null {
  return text === null ? null : (parsePartialDate(text)?.year ?? null);
}

/** The quarter of a partial date as `2003-Q2`; null for a year alone. */
export function quarterOf(text: string | null): string | null {
  if (text === null) return null;
  const d = parsePartialDate(text);
  const quarter = d?.quarter ?? null;
  return d === null || quarter === null ? null : `${d.year}-Q${quarter}`;
}

/** The sort order of two partial dates: by first day, the coarser first on a tie (a year before its January). Text
 *  that is not a date sorts after every date, alphabetically. */
export function comparePartialDates(a: string, b: string): number {
  const x = parsePartialDate(a);
  const y = parsePartialDate(b);
  if (x === null || y === null) {
    if (x !== null) return -1;
    if (y !== null) return 1;
    return a < b ? -1 : a > b ? 1 : 0;
  }
  return x.start - y.start || y.end - x.end;
}

/** A comparison of the filter language (`model/filter.ts`). */
export type DateOp = "=" | "<" | "<=" | ">" | ">=";

/** Whether `value` compares to `bound` by `op`, both as spans: `=` means inside; the others compare the value's first
 *  day (`<= 2004` is "starts before 2005", `> 2004` is "starts in 2005 or later"). */
export function dateHolds(value: PartialDate, op: DateOp, bound: PartialDate): boolean {
  switch (op) {
    case "=":
      return value.start >= bound.start && value.end <= bound.end;
    case "<":
      return value.start < bound.start;
    case "<=":
      return value.start < bound.end;
    case ">":
      return value.start >= bound.end;
    case ">=":
      return value.start >= bound.start;
  }
}

/** Whether the date starts between `from` and `to`, both spans included (`2002..2004` is 1 January 2002 to
 *  31 December 2004); null is an open end. */
export function dateWithin(value: PartialDate, from: PartialDate | null, to: PartialDate | null): boolean {
  return (from === null || value.start >= from.start) && (to === null || value.start < to.end);
}

const MONTH_WORDS: Record<string, number> = {
  jan: 1,
  feb: 2,
  mar: 3,
  apr: 4,
  may: 5,
  jun: 6,
  jul: 7,
  aug: 8,
  sep: 9,
  oct: 10,
  nov: 11,
  dec: 12,
};

/** A build's date as the image prints it (day, month, year: `26-03-04`, `08-10-2004`, `17-Nov-05`, `05.11.09`), as
 *  a day (`2004-03-26`); null for any other form. A two-digit year is 19yy from 80, else 20yy. */
export function buildDate(text: string): string | null {
  const m = /^(\d{1,2})[-.]([A-Za-z]{3}|\d{1,2})[-.](\d{2}|\d{4})$/.exec(text.trim());
  if (m === null) return null;
  const day = Number(m[1]);
  const month = /^\d/.test(m[2] ?? "") ? Number(m[2]) : (MONTH_WORDS[(m[2] ?? "").toLowerCase()] ?? 0);
  let year = Number(m[3]);
  if ((m[3] ?? "").length === 2) year += year >= 80 ? 1900 : 2000;
  const iso = `${String(year).padStart(4, "0")}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
  return parsePartialDate(iso) === null ? null : iso;
}
