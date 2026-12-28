// SPDX-License-Identifier: MPL-2.0
// The names of the phones a web page offers, for a page that runs none: the landing site says them when it is built.
// They are the tables' the app lists its models from (`cargo xtask gen ts` writes them): the core's, and the families'
// with modules of their own where the flag `models.early` is on (the app's `core/family.ts` decides it the same way).

import { FAMILIES } from "./families.ts";
import firmware from "./generated/firmware.json" with { type: "json" };
import { FLAGS, type FlagKey } from "./generated/protocol.ts";

/** The flag that offers the families' models. */
const EARLY: FlagKey = "models.early";

/** The models' names ("Nokia 9999"), in the order the app's Home has them. `flags` are an environment's
 *  (`deploy/env/<env>.json`'s, which may name none): a flag it leaves out has its default. */
export function offeredModels(flags: Readonly<Record<string, unknown>> = {}): string[] {
  const early = flags[EARLY] ?? FLAGS.find((f) => f.key === EARLY)?.value.default;
  const tables = early === true ? [firmware, ...FAMILIES.map((f) => f.table)] : [firmware];
  return tables.flatMap((t) => t.models.map((m) => m.model)).sort((a, b) => a.localeCompare(b));
}
