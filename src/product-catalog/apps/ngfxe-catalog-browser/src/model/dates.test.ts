// SPDX-License-Identifier: MPL-2.0
// Partial dates: parsed, shown at their own precision, sorted by first day, compared as spans; build dates.
import { describe, expect, it } from "vitest";

import {
  buildDate,
  comparePartialDates,
  dateHolds,
  dateWithin,
  formatPartialDate,
  parsePartialDate,
  quarterOf,
  yearOf,
} from "./dates.ts";

const d = (text: string) => {
  const parsed = parsePartialDate(text);
  if (parsed === null) throw new Error(text);
  return parsed;
};

describe("a partial date", () => {
  it("is a year, a quarter, a month or a day — and nothing else", () => {
    expect(d("2003")).toMatchObject({ precision: "year", year: 2003, quarter: null, month: null, day: null });
    expect(d("2003-Q2")).toMatchObject({ precision: "quarter", year: 2003, quarter: 2, month: null });
    expect(d("2003-06")).toMatchObject({ precision: "month", year: 2003, quarter: 2, month: 6, day: null });
    expect(d("2003-06-17")).toMatchObject({ precision: "day", year: 2003, quarter: 2, month: 6, day: 17 });
    expect(d(" 2003-11 ")).toMatchObject({ precision: "month", quarter: 4 });
    for (const bad of [
      "",
      "03",
      "2003-13",
      "2003-00",
      "2003-Q5",
      "2003-Q0",
      "2003-06-31",
      "2003-02-29",
      "2003/06",
      "June 2003",
      "2003-6",
      "2003-06-1",
      "20030617",
    ]) {
      expect(parsePartialDate(bad), bad).toBeNull();
    }
    expect(parsePartialDate("2004-02-29")).not.toBeNull();
  });

  it("spans the days it can mean", () => {
    const days = (text: string) => d(text).end - d(text).start;
    expect(days("2003")).toBe(365);
    expect(days("2004")).toBe(366);
    expect(days("2003-Q2")).toBe(91);
    expect(days("2003-Q4")).toBe(92);
    expect(days("2003-02")).toBe(28);
    expect(days("2003-12")).toBe(31);
    expect(days("2003-06-17")).toBe(1);
    expect(d("2003-Q1").start).toBe(d("2003").start);
    expect(d("2003-Q4").end).toBe(d("2004").start);
    expect(d("2003-12").end).toBe(d("2004-01-01").start);
  });

  it("is shown at its own precision, never a made-up day", () => {
    expect(formatPartialDate("2003")).toBe("2003");
    expect(formatPartialDate("2003-Q2")).toBe("Q2 2003");
    expect(formatPartialDate("2003-06")).toBe("Jun 2003");
    expect(formatPartialDate("2003-06-17")).toBe("17 Jun 2003");
    expect(formatPartialDate("2003-06-07")).toBe("7 Jun 2003");
    expect(formatPartialDate("sometime")).toBe("sometime");
    expect(yearOf("2003-Q2")).toBe(2003);
    expect(yearOf(null)).toBeNull();
    expect(yearOf("soon")).toBeNull();
    expect(quarterOf("2003-06-17")).toBe("2003-Q2");
    expect(quarterOf("2003-Q4")).toBe("2003-Q4");
    // a year alone has no quarter
    expect(quarterOf("2003")).toBeNull();
    expect(quarterOf(null)).toBeNull();
  });

  it("sorts by the earliest day it can mean, the coarser first where they start together", () => {
    const dates = ["2004-Q1", "2003-06-17", "2004", "2003-11", "2003", "2003-Q2", "2004-01", "2004-01-01", "2003-06"];
    expect([...dates].sort(comparePartialDates)).toEqual([
      "2003",
      "2003-Q2",
      "2003-06",
      "2003-06-17",
      "2003-11",
      "2004",
      "2004-Q1",
      "2004-01",
      "2004-01-01",
    ]);
    // text that is not a date sorts last
    expect(["unknown", "2005", "about 2004"].sort(comparePartialDates)).toEqual(["2005", "about 2004", "unknown"]);
    expect(comparePartialDates("2003-06", "2003-06")).toBe(0);
  });

  it("compares as a span: inside, starts before, starts on or after", () => {
    // `=`: inside
    expect(dateHolds(d("2003-06-17"), "=", d("2003"))).toBe(true);
    expect(dateHolds(d("2003-Q2"), "=", d("2003"))).toBe(true);
    expect(dateHolds(d("2003"), "=", d("2003"))).toBe(true);
    expect(dateHolds(d("2003-06"), "=", d("2003-Q2"))).toBe(true);
    // a year is not known to lie inside one of its quarters
    expect(dateHolds(d("2003"), "=", d("2003-Q2"))).toBe(false);
    expect(dateHolds(d("2004-01"), "=", d("2003"))).toBe(false);
    // `>=`: starts on or after the bound's first day; `>`: after its last
    expect(dateHolds(d("2004-Q2"), ">=", d("2004-Q2"))).toBe(true);
    expect(dateHolds(d("2004-04-01"), ">=", d("2004-Q2"))).toBe(true);
    expect(dateHolds(d("2004-03-31"), ">=", d("2004-Q2"))).toBe(false);
    expect(dateHolds(d("2004"), ">=", d("2004-Q2"))).toBe(false);
    expect(dateHolds(d("2004-12-31"), ">", d("2004"))).toBe(false);
    expect(dateHolds(d("2005"), ">", d("2004"))).toBe(true);
    // `<`: before the bound's first day; `<=`: before the day after its last
    expect(dateHolds(d("2004-12"), "<", d("2005"))).toBe(true);
    expect(dateHolds(d("2005"), "<", d("2005"))).toBe(false);
    expect(dateHolds(d("2005-06"), "<=", d("2005"))).toBe(true);
    expect(dateHolds(d("2006-01"), "<=", d("2005"))).toBe(false);
    // a range includes both ends; an open end has no bound
    expect(dateWithin(d("2002-01-01"), d("2002"), d("2004"))).toBe(true);
    expect(dateWithin(d("2004-12-31"), d("2002"), d("2004"))).toBe(true);
    expect(dateWithin(d("2005"), d("2002"), d("2004"))).toBe(false);
    expect(dateWithin(d("2001-Q4"), d("2002"), null)).toBe(false);
    expect(dateWithin(d("1999"), null, d("2004-Q2"))).toBe(true);
    expect(dateWithin(d("2004-07"), null, d("2004-Q2"))).toBe(false);
    expect(dateWithin(d("2010"), null, null)).toBe(true);
  });
});

describe("a build's date", () => {
  it("is read as its image prints it: day, month, year", () => {
    expect(buildDate("26-03-04")).toBe("2004-03-26");
    expect(buildDate("08-10-2004")).toBe("2004-10-08");
    expect(buildDate("17-Nov-05")).toBe("2005-11-17");
    expect(buildDate("09-Jun-2009")).toBe("2009-06-09");
    expect(buildDate("05.11.09")).toBe("2009-11-05");
    expect(buildDate("03-09-99")).toBe("1999-09-03");
    expect(buildDate("1-2-00")).toBe("2000-02-01");
  });

  it("is none where the text is no date", () => {
    for (const bad of ["", "2004-03-26x", "31-02-04", "12-Foo-04", "00-01-04", "26/03/04", "v4.40"])
      expect(buildDate(bad), bad).toBeNull();
  });
});
