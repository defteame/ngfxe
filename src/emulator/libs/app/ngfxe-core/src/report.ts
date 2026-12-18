// SPDX-License-Identifier: MPL-2.0
// An import's report (`ImportReport`): from its event, or for an import the core refused whole.

import type { ImportReport } from "./generated/protocol.ts";

/** The report an `import_report` event carries, without its type: the media it kept beside their images too, where it
 *  kept any. */
export function reportOf(e: ImportReport): ImportReport {
  const report: ImportReport = { images: e.images, phones: e.phones, left_out: e.left_out, notes: e.notes };
  return e.media == null ? report : { ...report, media: e.media };
}

/** The report of an import that took none of `names` in, each left out for `why`. */
export function noneTakenIn(names: readonly string[], why: string): ImportReport {
  return { images: 0, phones: 0, left_out: names.map((name) => ({ name, why })), notes: [] };
}
