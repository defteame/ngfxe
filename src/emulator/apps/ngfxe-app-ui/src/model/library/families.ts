// SPDX-License-Identifier: MPL-2.0
// The families of models still being brought up (`@ngfxe/core`'s FAMILIES), as the library and the gallery meet them:
// which a model is of, whether the library holds a family's phones or images, and a family's model's name for the
// words.

import { FAMILIES, familyOfBuild, familyOfProduct } from "@ngfxe/core";

import type { Library, Support } from "../../core/types";

/** The family of the model `product` where the page offers it apart (`offered`), else null. */
export function familyOfferedFor(product: string | null | undefined, offered: readonly string[]): string | null {
  const f = product ? familyOfProduct(product) : null;
  return f !== null && offered.includes(f) ? f : null;
}

/** Whether the library holds a phone or an image of `family`: by its model, or by the build its factory made (a core
 *  that runs today's modules identifies none of the family's images, but lists their builds). */
export function familyHeld(lib: Library, family: string): boolean {
  const ofImage = (i: Library["images"][number]) =>
    familyOfProduct(i.product) === family || (i.build !== "" && familyOfBuild(i.build) === family);
  const images = lib.images.filter(ofImage);
  return (
    images.length > 0 ||
    lib.phones.some(
      (p) => familyOfProduct(p.product) === family || (p.image != null && images.some((i) => i.key === p.image)),
    )
  );
}

/** The family the phone `key` is of, where the page offers it apart (`offered`): by its model, or by the build of the
 *  image it was made from; null for one of today's. */
export function familyOfPhone(lib: Library, key: string, offered: readonly string[]): string | null {
  const p = lib.phones.find((x) => x.key === key);
  if (!p) return null;
  const byModel = familyOfferedFor(p.product, offered);
  if (byModel !== null) return byModel;
  const build = lib.images.find((i) => i.key === p.image)?.build ?? "";
  const f = build === "" ? null : familyOfBuild(build);
  return f !== null && offered.includes(f) ? f : null;
}

/** A family's model's name for the words (`Nokia 6230`): its first model in the table, else in the family's own
 *  table, else the family's name. */
export function familyModel(support: Support | null, family: string | null): string {
  if (family === null) return "phone";
  const ofFamily = (t: Support | null | undefined) => t?.models.find((x) => familyOfProduct(x.product) === family);
  const m = ofFamily(support) ?? ofFamily(FAMILIES.find((f) => f.name === family)?.table);
  return m?.model ?? family;
}

/** Whether the model `product` is still being brought up (of a family apart). */
export function isEarly(product: string): boolean {
  return familyOfProduct(product) !== null;
}
