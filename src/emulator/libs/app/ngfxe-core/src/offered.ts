// SPDX-License-Identifier: MPL-2.0
// The phones of the tables the app lists its models from (`cargo xtask gen ts` writes them): the core's, and the
// families' with modules of their own. `offeredModels` has the names of those a web page offers, for a page that runs
// none: the landing site says them when it is built. A family's are among them where the flag that offers it is on
// (`Family.flag`; the app's `core/family.ts` decides it the same way).

import { FAMILIES, familiesOffered } from "./families.ts";
import firmware from "./generated/firmware.json" with { type: "json" };
import { FLAGS, type FlagKey, type ModelSupport, type Support } from "./generated/protocol.ts";

/** Every model of the tables, whether a page offers its family or not. */
export function everyModel(): readonly ModelSupport[] {
  return [firmware as Support, ...FAMILIES.map((f) => f.table)].flatMap((t) => t.models);
}

/** The models' names ("Nokia 9999"), in the order the app's Home has them. `flags` are an environment's
 *  (`deploy/env/<env>.json`'s, which may name none): a flag it leaves out has its default. */
export function offeredModels(flags: Readonly<Record<string, unknown>> = {}): string[] {
  const on = (key: FlagKey) => (flags[key] ?? FLAGS.find((f) => f.key === key)?.value.default) === true;
  const tables = [firmware, ...familiesOffered(on).map((f) => f.table)];
  return tables.flatMap((t) => t.models.map((m) => m.model)).sort((a, b) => a.localeCompare(b));
}
