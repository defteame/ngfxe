// SPDX-License-Identifier: MPL-2.0
// *Try it*'s addresses: the rule that gives each phone its `/try/<id>`, and the small page the build writes for it
// (`vite.config.ts` reads this file, so it imports nothing). `tryIt.ts` walks to the phone.

/** What an id opens: the pre-built image's build (the catalogue's and the die cache's name) and the model's name. */
export interface TryPhone {
  build: string;
  model: string;
}

/** The table, by id (a lower-case word after `/try/`). */
export type TryTable = Readonly<Record<string, TryPhone>>;

/** A model of the firmware tables, as far as its address needs it. */
export interface TryModel {
  model: string;
  /** Its builds; `die`: the image the factory makes of one, by its sum. */
  builds: readonly { build: string; firmware: string; die: string }[];
}

/** The id of a model: the word of its name with its number, in lower case; null for a name without one. */
export function tryIdOf(model: string): string | null {
  const number =
    model
      .split(" ")
      .find((word) => /\d/.test(word))
      ?.toLowerCase() ?? "";
  return isTryId(number) ? number : null;
}

/** Two builds in order, the one with the later firmware first, by the numbers its version is made of. */
function laterFirst(a: { firmware: string }, b: { firmware: string }): number {
  const [x, y] = [a, b].map((v) => (v.firmware.match(/\d+/g) ?? []).map(Number)) as [number[], number[]];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const by = (y[i] ?? -1) - (x[i] ?? -1);
    if (by !== 0) return by;
  }
  return 0;
}

/** What each id opens: every model the factory makes an image of, by its number, with its latest firmware. Whether a
 *  registry lists that image, and a page offers the model's family, is asked when the address is opened. */
export function tryTable(models: readonly TryModel[]): TryTable {
  const phones = models.flatMap(({ model, builds }): [string, TryPhone][] => {
    const id = tryIdOf(model);
    const latest = builds.filter((b) => b.die !== "").sort(laterFirst)[0];
    return id === null || latest === undefined ? [] : [[id, { build: latest.build, model }]];
  });
  return Object.fromEntries(phones);
}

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
