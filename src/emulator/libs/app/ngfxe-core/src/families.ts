// SPDX-License-Identifier: MPL-2.0
// The phone families whose web modules a page loads only for them: today the TIKU family (the Nokia 6230), being
// brought up. Each has its models as the factory's table would list them (`cargo xtask gen ts` writes them,
// ./generated/firmware-<family>.json), the worker of its machine module (the LLE module's core with the family: it
// holds the whole library and runs every phone, so a page switches to it while it holds or makes one of the family's
// phones) and the worker of its factory module (the family's packages identified and their images built). A page that
// never offers the family, or never meets one of its phones, downloads none of it.

import tiku from "./generated/firmware-tiku.json" with { type: "json" };
import type { Support } from "./generated/protocol.ts";
import { workerName, type WorkerConfig } from "./worker/config.ts";

/** A family whose modules a page loads only for it. */
export interface Family {
  /** Its name, the catalogue's. */
  readonly name: string;
  /** Its models, as the factory's table would list them. */
  readonly table: Support;
}

/** The families, in the catalogue's order. */
export const FAMILIES: readonly Family[] = [{ name: "tiku", table: tiku as Support }];

/** The family of the model `product` (a type designator), null for one of today's. */
export function familyOfProduct(product: string): string | null {
  return FAMILIES.find((f) => f.table.models.some((m) => m.product === product))?.name ?? null;
}

/** The family of the build `build` (a build's id, or a die id it names: `<build>[-<variant>][-bare]`), null for one
 *  of today's. */
export function familyOfBuild(build: string): string | null {
  const named = (id: string) => build === id || build.startsWith(`${id}-`);
  return (
    FAMILIES.find((f) =>
      f.table.models.some((m) => m.builds.some((b) => named(b.build) || b.dies.some((d) => named(d.id)))),
    )?.name ?? null
  );
}

/** Whether `name` is one of the families. */
export function isFamily(name: string): boolean {
  return FAMILIES.some((f) => f.name === name);
}

/** The table `t` with the models of the families `offered` added where it does not list them (a host built with a
 *  family lists them itself), sorted by model as the factory sorts them. */
export function withFamilies(t: Support, offered: readonly string[]): Support {
  const added = FAMILIES.filter((f) => offered.includes(f.name))
    .flatMap((f) => f.table.models)
    .filter((m) => !t.models.some((x) => x.product === m.product));
  if (added.length === 0) return t;
  const models = [...t.models, ...added].sort((a, b) => (a.model < b.model ? -1 : a.model > b.model ? 1 : 0));
  return { ...t, models };
}

/** The worker of `family`'s machine module, its settings in its name as the LLE module's worker reads them (its
 *  translator's makers, for a phone of today's families run in it; its built-in sounds' folder). */
export function familyCoreWorker(family: string, config: WorkerConfig): Worker {
  const name = workerName(true, config);
  switch (family) {
    case "tiku":
      return new Worker(new URL("./worker-tiku.ts", import.meta.url), { type: "module", name });
    default:
      throw new Error(`no machine module for the family ${family}`);
  }
}

/** The worker of `family`'s factory module. */
export function familyFactoryWorker(family: string): Worker {
  switch (family) {
    case "tiku":
      return new Worker(new URL("./factory/worker-tiku.ts", import.meta.url), {
        type: "module",
        name: `ngfxe-factory-${family}`,
      });
    default:
      throw new Error(`no factory module for the family ${family}`);
  }
}
