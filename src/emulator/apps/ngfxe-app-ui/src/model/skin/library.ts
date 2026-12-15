// SPDX-License-Identifier: MPL-2.0

// The Skins page's words and order: what a card says of a skin's checks and the phones it fits (named as Home names
// them), the skins in Home's order of phones, the look a card shows first and its picture, the id a duplicate is
// offered, and when a draft was last changed. The library is the core's (`skin_library`): nothing here reads or checks
// a skin.

import { SKIN5, type SkinDraft, type SkinEntry, type SkinGlass, type SkinPackage } from "@ngfxe/core";

/** A phone's marketing name by its type designator (`Nokia 6220` for `RH-20`), or none where nothing names it. */
export type NameOf = (product: string) => string | undefined;

/** A card's state: the checks passing, or how many findings there are to fix, in words. */
export function stateWords(pkg: Pick<SkinPackage, "findings">): string {
  const n = pkg.findings.length;
  return n === 0 ? "Checks pass" : `${String(n)} to fix`;
}

/** Whether a package's `fits` is every phone's (`["*"]`). */
export function fitsEvery(fits: readonly string[]): boolean {
  return fits.includes("*");
}

/** Whether a package is for a phone the page offers (`offers`, by type designator): not where it names its phones and
 *  none of them is. */
export function fitsOffered(pkg: Pick<SkinPackage, "fits">, offers: (product: string) => boolean): boolean {
  return pkg.fits.length === 0 || fitsEvery(pkg.fits) || pkg.fits.some(offers);
}

/** A phone as Home names it: its marketing name and its type designator (`Nokia 6220 (RH-20)`); the designator alone
 *  where nothing names it. */
export function phoneName(product: string, nameOf: NameOf): string {
  const name = nameOf(product);
  return name === undefined || name === "" || name === product ? product : `${name} (${product})`;
}

/** What a package fits, in words: every phone it names as Home names it (`Fits the Nokia 6220 (RH-20) and the Nokia
 *  6610i (RM-37)`), or every phone. */
export function fitsWords(pkg: Pick<SkinPackage, "fits">, nameOf: NameOf): string {
  if (fitsEvery(pkg.fits)) return "Fits every phone";
  if (pkg.fits.length === 0) return "Fits no phone";
  const each = pkg.fits.map((p) => `the ${phoneName(p, nameOf)}`);
  const last = each.pop() ?? "";
  return `Fits ${each.length === 0 ? last : `${each.join(", ")} and ${last}`}`;
}

/** What a package fits, as a labelled row's words: every phone it names as Home names it, joined by commas
 *  (`Nokia 6220 (RH-20), Nokia 6610i (RM-37)`), every phone, or none. */
export function fitsList(pkg: Pick<SkinPackage, "fits">, nameOf: NameOf): string {
  if (fitsEvery(pkg.fits)) return "Every phone";
  if (pkg.fits.length === 0) return "None";
  return pkg.fits.map((p) => phoneName(p, nameOf)).join(", ");
}

/** The phone a draft's document fits first, as Home names it, or null where it names none (or every phone). */
export function draftPhone(draft: Pick<SkinDraft, "fits">, nameOf: NameOf): string | null {
  const first = draft.fits[0];
  return first === undefined || fitsEvery(draft.fits) ? null : phoneName(first, nameOf);
}

/** Packages (or drafts) in Home's order of phones: by the name of the phone each fits first (a phone nothing names by
 *  its designator), as Home sorts its models; those that fit every phone, or none, after them; alike, in the order
 *  given. */
export function byPhone<T extends Pick<SkinPackage, "fits">>(list: readonly T[], nameOf: NameOf): T[] {
  const key = (p: T): string | null => {
    const first = p.fits[0];
    return first === undefined || fitsEvery(p.fits) ? null : (nameOf(first) ?? first);
  };
  return list
    .map((p, i) => ({ p, i, k: key(p) }))
    .sort((a, b) => {
      if (a.k === null || b.k === null) return a.k === b.k ? a.i - b.i : a.k === null ? 1 : -1;
      return a.k.localeCompare(b.k) || a.i - b.i;
    })
    .map((x) => x.p);
}

/** The look a package's card shows first: its first picture look (the one its own front is of), else its first. */
export function firstLook(pkg: Pick<SkinPackage, "skins">): SkinEntry | undefined {
  return pkg.skins.find((s) => s.kind === "picture") ?? pkg.skins[0];
}

/** A model's picture as the skin library lists it: the built-in package and the look its default skin names
 *  (`package/look`; `package` alone, or a look it has not: its first), that look's front picture, the phone's frame in
 *  it and its monochrome display's glass; null where the library lists no such package or the look has no picture (a
 *  generic one). */
export function modelLook(
  packages: readonly SkinPackage[],
  skin: string,
): {
  pkg: SkinPackage;
  file: string;
  frame: [number, number, number, number] | null;
  glass: SkinGlass | null;
} | null {
  if (skin === "") return null;
  const [id = "", lookId = ""] = skin.split("/");
  const pkg = packages.find((p) => p.id === id && p.built_in);
  if (pkg === undefined) return null;
  const look = (lookId === "" ? undefined : pkg.skins.find((s) => s.id === lookId)) ?? firstLook(pkg);
  if (look === undefined) return null;
  const file = lookFront(pkg, look);
  if (file === null) return null;
  const own = look.front === file;
  return { pkg, file, frame: own ? (look.frame ?? null) : null, glass: own ? (look.glass ?? null) : null };
}

/** A look's name on its chip: its title, or the package's where it has none; a 3D model's said so. */
export function lookWords(look: Pick<SkinEntry, "title" | "kind">, packageTitle: string): string {
  const name = look.title === "" ? packageTitle : look.title;
  return look.kind === "model" ? `${name} (3D)` : name;
}

/** A look's dot as CSS: its swatch's colour (`#rrggbb`), or null where it has none. */
export function swatchColour(swatch: SkinEntry["swatch"]): string | null {
  if (swatch === null) return null;
  const h = (n: number) =>
    Math.max(0, Math.min(255, Math.round(n)))
      .toString(16)
      .padStart(2, "0");
  return `#${h(swatch[0])}${h(swatch[1])}${h(swatch[2])}`;
}

/** The picture a card shows of a package's look: the look's own front where the core names it, else the package's
 *  front for the look it is of (its first picture look); null for a look with no picture (a generic one). */
export function lookFront(pkg: Pick<SkinPackage, "skins" | "front">, look: SkinEntry): string | null {
  if (look.front != null) return look.front;
  return look.kind === "picture" && firstLook(pkg)?.id === look.id ? (pkg.front ?? null) : null;
}

/** The id a duplicate of `from` is offered (the core holds it to the id rules): `from` with `-copy`, then `-copy-2`,
 *  `-copy-3`… the first that no package listed has. */
export function offeredId(from: string, taken: readonly string[]): string {
  const first = `${from}-copy`;
  if (!taken.includes(first)) return first;
  for (let n = 2; ; n++) {
    const id = `${from}-copy-${String(n)}`;
    if (!taken.includes(id)) return id;
  }
}

/** A package's or a look's id's form: lower-case letters and digits in words joined by hyphens. */
export const ID_FORM = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;

/** Whether `id` can be a package's id as people type it: a folder's name, of lower-case letters, digits and hyphens
 *  (the core's rule decides; this only keeps the dialog's button from offering what it would refuse). */
export function idLooksRight(id: string): boolean {
  return id.length <= SKIN5.maxId && ID_FORM.test(id);
}

/** When a draft was last changed, in words from `now` (milliseconds since 1970): "changed 12 minutes ago". */
export function changedWords(draft: Pick<SkinDraft, "changed">, now: number): string {
  const s = Math.max(0, Math.round((now - draft.changed) / 1000));
  if (s < 60) return "changed just now";
  const m = Math.round(s / 60);
  if (m < 60) return `changed ${String(m)} minute${m === 1 ? "" : "s"} ago`;
  const h = Math.round(m / 60);
  if (h < 48) return `changed ${String(h)} hour${h === 1 ? "" : "s"} ago`;
  const d = Math.round(h / 24);
  return `changed ${String(d)} days ago`;
}
