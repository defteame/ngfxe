// SPDX-License-Identifier: MPL-2.0
// *Try it*'s table: what each `/try/<id>` opens, and the small page the build writes for it (`vite.config.ts` reads
// this file, so it imports nothing). `tryIt.ts` walks to the phone.

/** What an id opens: the pre-built image's build (the catalogue's and the die cache's name) and the model's name. */
export interface TryPhone {
  build: string;
  model: string;
}

/** The table, by id (a lower-case word after `/try/`). */
export type TryTable = Readonly<Record<string, TryPhone>>;

/** The phones a *Try it* address opens, with each row's basis:
 *
 *  - `6220`: the Nokia 6220 (RH-20), MCU software 06.34 (`rh20-0634`): the newer of the model's two builds in the
 *    product catalog (`ngfxe-products-upp`'s rh20: 04.08, 06.34), and one `deploy/images/listings.toml` lists for both
 *    hosted environments.
 *  - `6230`: the Nokia 6230 (RH-12), MCU software 05.50 (`rh12-v0550`);
 *  - `6600`: the Nokia 6600 (NHL-10), software 5.53.0 (`nhl10-v5.53.0`);
 *  - `7610`: the Nokia 7610 (RH-51), software 4.0421.4 (`rh51-v4.0421.4`);
 *  - `9500`: the Nokia 9500 Communicator (RA-2), its modem's software 4.55.01 (`ra2-v4.55.01`).
 *
 *  The last four are each the one build of the model whose image the listings have, for both environments too but the
 *  9500's, which only a development site lists yet. Their families have web modules of their own, so the id names a
 *  phone only on a page that offers the family (`../../core/family.ts`). */
export const TRY_PHONES: TryTable = {
  "6220": { build: "rh20-0634", model: "Nokia 6220" },
  "6230": { build: "rh12-v0550", model: "Nokia 6230" },
  "6600": { build: "nhl10-v5.53.0", model: "Nokia 6600" },
  "7610": { build: "rh51-v4.0421.4", model: "Nokia 7610" },
  "9500": { build: "ra2-v4.55.01", model: "Nokia 9500 Communicator" },
};

/** The preference that remembers the phone an id made: `ngfxe.try.<id>` → the phone's key. */
export function rememberedKey(id: string): string {
  return `ngfxe.try.${id}`;
}

/** An id's row of `table`, or null (an own property only: `toString` is no id). */
export function tryPhoneOf(table: TryTable, id: string): TryPhone | null {
  return Object.hasOwn(table, id) ? (table[id] ?? null) : null;
}

/** The page the build writes at `try/<id>/index.html`: a refresh to the app (two folders up) with `?try=<id>` (no
 *  script, so the site's no-inline-script policy holds) and a link for a browser that does not follow it. Served at
 *  `/try/<id>/`. */
export function tryPage(id: string): string {
  const to = `../../?try=${encodeURIComponent(id)}`;
  return `<!doctype html>
<!-- SPDX-License-Identifier: MPL-2.0 -->
<!-- Try it: the app opens one phone straight away (written by the app's build from its table, src/model/library/tryPhones.ts). -->
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<meta name="referrer" content="no-referrer">
<meta http-equiv="refresh" content="0; url=${to}">
<title>ngfxe</title>
</head>
<body>
<p><a href="${to}">Open the phone in ngfxe</a></p>
</body>
</html>
`;
}

/** Whether `id` can name a page of the build (`try/<id>/`): lower-case letters, digits and dashes. */
export function isTryId(id: string): boolean {
  return /^[a-z0-9][a-z0-9-]{0,31}$/.test(id);
}
