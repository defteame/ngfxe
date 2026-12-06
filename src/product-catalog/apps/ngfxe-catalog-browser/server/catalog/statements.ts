// SPDX-License-Identifier: MPL-2.0
// The app's readings of a statement's words: the bands a Radio statement names, the earliest year of a Dates statement.

import type { Fact } from "../../src/model/wire.ts";

/** Band numbers, in MHz. */
const BAND_NUMBERS = new Set([
  "450",
  "480",
  "700",
  "750",
  "800",
  "850",
  "900",
  "1500",
  "1700",
  "1800",
  "1900",
  "2000",
  "2100",
  "2600",
]);
const SYSTEMS: [RegExp, string][] = [
  [/^(?:e-?|p-?|r-?)?gsm$/i, "GSM"],
  [/^(?:dcs|pcn)$/i, "GSM"],
  [/^(?:wcdma|umts|w-cdma)$/i, "WCDMA"],
  [/^cdma(?:2000)?$/i, "CDMA"],
  [/^tdma$/i, "TDMA"],
  [/^d?amps$/i, "AMPS"],
];

/** Words that neither name a system nor end its run of bands, such as GSM's data services in
 *  `GSM/GPRS/EGPRS 850/900`. */
const NEUTRAL = /^(?:and|or|band|bands|dual|tri|triple|quad|single|MHz|e|&|GPRS|EGPRS|EDGE|HSCSD)$/i;

/** The bands a Radio statement names, each once in the order read: `GSM 850 / 900 / 1800` is GSM 850, GSM 900 and
 *  GSM 1800. A number that is no band (a data rate, a power level) or follows no system is skipped. */
export function bandsOf(statement: string): string[] {
  const out: string[] = [];
  let system: string | null = null;
  for (const token of statement.split(/[\s/,;()+]+/)) {
    if (token === "") continue;
    const sys = SYSTEMS.find(([re]) => re.test(token));
    if (sys !== undefined) {
      system = sys[1];
      continue;
    }
    // `GSM900`, `EGSM900/1800`: the system and its first band written together
    const joined = /^([A-Za-z-]+?)(\d{3,4})$/.exec(token);
    const joinedSys = joined === null ? undefined : SYSTEMS.find(([re]) => re.test(joined[1] ?? ""));
    if (joined !== null && joinedSys !== undefined) system = joinedSys[1];
    // `1800MHz`, and `E900` (the extended band's letter on the number)
    const number =
      joined !== null && joinedSys !== undefined
        ? (joined[2] ?? "")
        : token.replace(/MHz$/i, "").replace(/^[EPR](?=\d)/, "");
    if (system !== null && BAND_NUMBERS.has(number)) {
      const band = `${system} ${number}`;
      if (!out.includes(band)) out.push(band);
    } else if (!NEUTRAL.test(token) && !/^\d/.test(token)) {
      // any other word ends the system's run of bands
      system = null;
    }
  }
  return out;
}

/** The earliest year a Dates statement names (1990 to 2019: the catalog's years), or null. */
export function earliestYear(statements: readonly Fact[]): number | null {
  let year: number | null = null;
  for (const s of statements) {
    for (const m of (s.value ?? "").matchAll(/(?<!\d)(199\d|20[01]\d)(?!\d)/g)) {
      const y = Number(m[1]);
      if (year === null || y < year) year = y;
    }
  }
  return year;
}
