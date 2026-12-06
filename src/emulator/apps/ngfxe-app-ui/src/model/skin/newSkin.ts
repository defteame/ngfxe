// SPDX-License-Identifier: MPL-2.0
// A new skin of the person's own, as the Skins page's *New skin…* makes it: the smallest package the format takes. Its
// id comes from its name, it fits the one phone chosen, and it has one look: a photo of the phone's front (the whole
// picture its frame, credited as the person's own until they say more, its licence and source theirs to give before
// they share it) or the phone drawn in the app's own colours. The core checks it whole and writes it
// (`Core.skinNew`); the editor then opens it to place the keys on the photo or to set the colours.

import { SKIN5, type Skin5Look, type Skin5Package } from "@ngfxe/core";

import type { NewPicture, PictureFormat } from "../skin-edit/document";

/** How a new skin starts: from a photo of the phone's front, or with the phone drawn in colours. */
export type NewSkinStart = { readonly kind: "colours" } | { readonly kind: "photo"; readonly picture: NewPicture };

/** What *New skin…* asks: its name, the phone it fits (a type designator, `RH-20`), and how it starts. */
export interface NewSkinIn {
  readonly title: string;
  readonly product: string;
  readonly start: NewSkinStart;
}

/** A new skin as the core takes it: its id, its manifest's text, and the picture it brings, if any. */
export interface NewSkin {
  readonly id: string;
  readonly manifest: string;
  readonly files: readonly { readonly name: string; readonly bytes: Uint8Array }[];
}

/** The credit a person's own photo starts with, until they say whose it is. */
export const OWN_PHOTO_CREDIT = "My photo";

/** Who made a new skin, until they say. */
const AUTHOR = "Me";

/** A package's title's longest form (`docs/formats/skin.md`: one line of at most 120 characters). */
export const MAX_SKIN_TITLE = 120;

/** A picture's file's extension by its format: a JPEG's `.jpg`, as the format names it. */
const EXTENSION: Readonly<Record<PictureFormat, string>> = { jpeg: "jpg", png: "png", webp: "webp", svg: "svg" };

/** The id a new skin named `title` takes: its words in lower case joined by hyphens (`My blue 6220` →
 *  `my-blue-6220`), `my-skin` where none are left, and a number after it where the id is `taken` (`my-skin-2`). */
export function newSkinId(title: string, taken: readonly string[]): string {
  const words =
    title
      .normalize("NFKD")
      .replace(/[̀-ͯ]/g, "")
      .toLowerCase()
      .match(/[a-z0-9]+/g) ?? [];
  // room for a number after it
  let base = words
    .join("-")
    .slice(0, SKIN5.maxId - 4)
    .replace(/-+$/, "");
  if (base === "") base = "my-skin";
  if (base === SKIN5.generic) base = "generic-skin";
  if (!taken.includes(base)) return base;
  for (let n = 2; ; n++) {
    const id = `${base}-${String(n)}`;
    if (!taken.includes(id)) return id;
  }
}

/** Why `title` is no skin's name, in words; null where it is one. */
export function newSkinTitleRefusal(title: string): string | null {
  const t = title.trim();
  if (t === "") return "A skin needs a name.";
  if (/[\r\n]/.test(title)) return "A skin's name is one line.";
  if (t.length > MAX_SKIN_TITLE) return `A skin's name is ${String(MAX_SKIN_TITLE)} characters at most.`;
  return null;
}

/** The new skin `n` under the id `id`: its manifest's text (the core writes it in its canonical form) and the photo
 *  it brings. */
export function newSkin(n: NewSkinIn, id: string): NewSkin {
  const { start } = n;
  const file = start.kind === "photo" ? `front.${EXTENSION[start.picture.format]}` : null;
  const look: Skin5Look =
    start.kind === "photo"
      ? {
          kind: "picture",
          id: "photo",
          title: "Photo",
          views: [
            {
              side: "front",
              picture: { file: file ?? "", credit: OWN_PHOTO_CREDIT },
              frame: [0, 0, start.picture.size[0], start.picture.size[1]],
            },
          ],
        }
      : { kind: "generic", id: "colours", title: "Colours", colours: {} };
  const manifest: Skin5Package = {
    schema: SKIN5.schema,
    id,
    title: n.title.trim(),
    version: 1,
    author: AUTHOR,
    fits: [n.product],
    looks: [look],
  };
  return {
    id,
    manifest: JSON.stringify(manifest),
    files: start.kind === "photo" && file !== null ? [{ name: file, bytes: start.picture.bytes }] : [],
  };
}
