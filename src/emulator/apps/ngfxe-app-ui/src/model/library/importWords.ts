// SPDX-License-Identifier: MPL-2.0
// An import's report as a toast.

import type { ImportReport, LeftOut } from "../../core/types";
import { count } from "./words";

/** A file the import left out: `Poly3D.jar not imported: a Java app: install it on a running phone (…)`. */
export function leftOutWords(l: LeftOut): string {
  return `${l.name} not imported: ${l.why}`;
}

/** How many left-out files a toast names; the rest are counted. */
const LEFT_SHOWN = 3;

/** An import's report: what it imported ("1 flash image and 1 phone instance imported"), the host's notes, then the
 *  files left out, the first three named. */
export function importWords(r: ImportReport): string {
  const parts = [
    ...(r.images > 0 ? [count(r.images, "flash image")] : []),
    ...(r.phones > 0 ? [count(r.phones, "phone instance")] : []),
  ];
  const more = r.left_out.length - LEFT_SHOWN;
  const said = [
    ...(parts.length > 0 ? [`${parts.join(" and ")} imported`] : []),
    ...r.notes,
    ...r.left_out.slice(0, LEFT_SHOWN).map(leftOutWords),
    ...(more > 0 ? [`${count(more, "more file")} not imported`] : []),
  ];
  return said.length > 0 ? said.join(" · ") : "Nothing new to import";
}
