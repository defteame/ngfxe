// SPDX-License-Identifier: MPL-2.0
// An import's report as a toast.

import type { ImportReport, LeftOut } from "../../core/types";
import { count } from "./words";

/** Files left out for one reason: their names, in the report's order, and the reason. */
interface LeftTogether {
  names: readonly string[];
  why: string;
}

/** `a`, `a and b`, `a, b and c`. */
export function namesWords(names: readonly string[]): string {
  return names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1) ?? ""}`;
}

/** Files the import left out, those of one reason together, in the order the report first names each reason. */
function together(left: readonly LeftOut[]): LeftTogether[] {
  const out: { names: string[]; why: string }[] = [];
  for (const l of left) {
    const same = out.find((t) => t.why === l.why);
    if (same) same.names.push(l.name);
    else out.push({ names: [l.name], why: l.why });
  }
  return out;
}

/** Files the import left out for one reason, said once: `Poly3D.jar not imported: a Java app: install it on a running
 *  phone (…)`; `final.nor and final.nand not imported: This is the Nokia 6230's flash image (RH-12). …`. */
export function leftOutWords(l: LeftOut | LeftTogether): string {
  return `${namesWords("names" in l ? l.names : [l.name])} not imported: ${l.why}`;
}

/** The files an import left out, a line for each reason (its files named together), at most `most` files named; and
 *  how many are not. */
export function leftOutLines(
  left: readonly LeftOut[],
  most = Number.POSITIVE_INFINITY,
): { lines: string[]; more: number } {
  const lines: string[] = [];
  let named = 0;
  for (const t of together(left)) {
    if (named >= most) break;
    const names = t.names.slice(0, most - named);
    lines.push(leftOutWords({ names, why: t.why }));
    named += names.length;
  }
  return { lines, more: left.length - named };
}

/** How many left-out files a toast names; the rest are counted. */
const LEFT_SHOWN = 3;

/** An import's report: what it imported ("1 flash image and 1 phone instance imported"), the host's notes, then the
 *  files left out, those of one reason together, the first three named. */
export function importWords(r: ImportReport): string {
  const parts = [
    ...(r.images > 0 ? [count(r.images, "flash image")] : []),
    ...(r.phones > 0 ? [count(r.phones, "phone instance")] : []),
  ];
  const { lines, more } = leftOutLines(r.left_out, LEFT_SHOWN);
  const said = [
    ...(parts.length > 0 ? [`${parts.join(" and ")} imported`] : []),
    ...r.notes,
    ...lines,
    ...(more > 0 ? [`${count(more, "more file")} not imported`] : []),
  ];
  return said.length > 0 ? said.join(" · ") : "Nothing new to import";
}
