// SPDX-License-Identifier: MPL-2.0
// A picture file picked by the person, read as a new picture of the package (`../../model/skin-edit/pictureRead.ts`),
// with the rights its dialog's fields give it. *Replace picture…* and the Structure panel's dialogs that add a picture
// look or a view read their file so.

import type { PictureIn } from "../../model/skin-edit/structureOps";
import type { Picked } from "../../model/skin-edit/pictureRead";

export { decodedSize, pictureOf, type Picked } from "../../model/skin-edit/pictureRead";

/** What a dialog's picture fields say (`./PictureInFields.tsx`), as they come in. */
export interface PictureRightsIn {
  readonly picked: Picked | null;
  readonly credit: string;
  readonly licence: string;
  readonly source: string;
  readonly terms: string;
}

/** The fields empty. */
export const NO_PICTURE: PictureRightsIn = { picked: null, credit: "", licence: "", source: "", terms: "" };

/** The fields' picture as an operation takes it (`model/skin-edit/structureOps.ts`'s `PictureIn`); null until a
 *  picture is read and its credit given. */
export function pictureInOf(v: PictureRightsIn): PictureIn | null {
  const { picked } = v;
  if (picked === null || !("picture" in picked) || v.credit.trim() === "") return null;
  const url = v.source.trim();
  return {
    file: picked.name,
    picture: picked.picture,
    credit: v.credit.trim(),
    ...(v.licence === "" ? {} : { licence: v.licence }),
    ...(url === "" ? {} : { sources: [{ url }] }),
    ...(v.terms.trim() === "" ? {} : { terms: v.terms.trim() }),
  };
}
