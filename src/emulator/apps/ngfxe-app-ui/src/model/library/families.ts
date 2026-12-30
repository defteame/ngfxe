// SPDX-License-Identifier: MPL-2.0
// The families of models with web modules of their own (`@ngfxe/core`'s FAMILIES), as the library and the gallery meet
// them: which a model is of, whether the library holds a family's phones or images, and a family's model's name for the
// words.

import { FAMILIES, familyOfBoard, familyOfBuild, familyOfProduct, nandOf, type Nand } from "@ngfxe/core";

import type { Library, PhoneCard, Support } from "../../core/types";

/** The family of the model `product` where the page offers it apart (`offered`), else null. */
export function familyOfferedFor(product: string | null | undefined, offered: readonly string[]): string | null {
  const f = product ? familyOfProduct(product) : null;
  return f !== null && offered.includes(f) ? f : null;
}

/** What a card is read with: the families the page offers apart, and the one whose module the core runs (null: today's
 *  modules). */
export interface Apart {
  families: readonly string[];
  family: string | null;
}

/** Whether the phone or image `card` is of a family the page offers apart whose module the core does not run: the core
 *  lists it by its model alone, and what opens it (Start, Configure) loads that module first. */
export function elsewhere(card: Pick<PhoneCard, "product">, s: Apart): boolean {
  const f = familyOfferedFor(card.product, s.families);
  return f !== null && f !== s.family;
}

/** Why the phone or image `card` cannot run, null where it can: what the core says of it, but for one another module
 *  runs (`elsewhere`), which that core cannot judge. */
export function whyNot(card: Pick<PhoneCard, "product" | "why">, s: Apart): string | null {
  return elsewhere(card, s) ? null : (card.why ?? null);
}

/** The library `lib` as another module's core listed it, for the page whose core runs `family`'s module from now on: what that
 *  core said of the family's phones and images, which it could not read, is not said until this one has listed them,
 *  and their panels are left out (`readBy`). */
export function unjudged(lib: Library, family: string | null): Library {
  if (family === null) return lib;
  const theirs = (c: Pick<PhoneCard, "product">) => familyOfProduct(c.product) === family;
  const card = <T extends Pick<PhoneCard, "product" | "why">>(c: T): T =>
    theirs(c) && c.why != null ? { ...c, why: null } : c;
  const unread = new Set([...lib.phones, ...lib.images].filter(theirs).map((c) => c.key));
  return {
    ...lib,
    phones: lib.phones.map(card),
    images: lib.images.map(card),
    panels: lib.panels.filter(([key]) => !unread.has(key)),
  };
}

/** Whether the phone or image `key` is as `family`'s own module read it: the page's core runs that module (`running`),
 *  and `lib` is its listing, not yet the one the module before it left (`unjudged`). */
export function readBy(lib: Library | null, key: string, family: string, running: string | null): boolean {
  return family === running && lib?.panels.some(([k]) => k === key) === true;
}

/** Whether the library holds a phone or an image of `family`: by its model, by the build its factory made (a core
 *  that runs today's modules identifies none of the family's images, but lists their builds), or by the board a phone
 *  was made as (one brought in whose image is not here: today's core names it from the phone's record). */
export function familyHeld(lib: Library, family: string): boolean {
  const ofImage = (i: Library["images"][number]) =>
    familyOfProduct(i.product) === family || (i.build !== "" && familyOfBuild(i.build) === family);
  const images = lib.images.filter(ofImage);
  return (
    images.length > 0 ||
    lib.phones.some(
      (p) =>
        familyOfProduct(p.product) === family ||
        familyOfBoard(p.board) === family ||
        (p.image != null && images.some((i) => i.key === p.image)),
    )
  );
}

/** The family the phone `key` is of, where the page offers it apart (`offered`): by its model, by the build of the
 *  image it was made from, or by the board it was made as; null for one of today's. */
export function familyOfPhone(lib: Library, key: string, offered: readonly string[]): string | null {
  const p = lib.phones.find((x) => x.key === key);
  if (!p) return null;
  const byModel = familyOfferedFor(p.product, offered);
  if (byModel !== null) return byModel;
  const build = lib.images.find((i) => i.key === p.image)?.build ?? "";
  const f = (build === "" ? null : familyOfBuild(build)) ?? familyOfBoard(p.board);
  return f !== null && offered.includes(f) ? f : null;
}

/** A family's model's name for the words (`Nokia 6230`): that of `product` where it is one of the family's, else its
 *  first model's, in the table, else in the family's own table; else the family's name. */
export function familyModel(support: Support | null, family: string | null, product: string | null = null): string {
  if (family === null) return "phone";
  const ofFamily = (t: Support | null | undefined) => {
    const models = t?.models.filter((x) => familyOfProduct(x.product) === family) ?? [];
    return models.find((x) => x.product === product) ?? models[0];
  };
  const m = ofFamily(support) ?? ofFamily(FAMILIES.find((f) => f.name === family)?.table);
  return m?.model ?? family;
}

/** Whether the model `product` is of a family apart, whose web modules are its own. */
export function isEarly(product: string): boolean {
  return familyOfProduct(product) !== null;
}

/** How many of the page's models (`models`, its table's) the Android app runs: all but the families', whose modules it
 *  doesn't carry. */
export function inAndroid(models: readonly { readonly product: string }[]): number {
  return models.filter((m) => !isEarly(m.product)).length;
}

/** What the second flash memory of the model `product` holds, in a file of its own: the Gallery (the 6230's), or the
 *  phone's software and its person's files (the 9500's); null for a model of one. */
export function secondMemory(product: string): Nand | null {
  return nandOf(product);
}
