// SPDX-License-Identifier: MPL-2.0
// *Replace picture…*: the view shown given a new picture — a photo (WebP, PNG, JPEG) or a drawing (SVG) — the shapes
// drawn on it kept. Its size is read from the file (a raster picture's pixels, an SVG's `viewBox`: one user unit a
// picture pixel, its root's width and height the viewBox's), at most 16,384 a side. Nothing of the old picture's rights
// stays: its credit, terms, licence, sources, original and cutout all go (`model/skin-edit/pictures.ts`'s
// `replacePicture`), so the dialog asks for the new picture's own — its credit at least, and its licence, source and
// terms where the person has them. Whether an SVG drawing keeps to the rest of the format's static profile is the
// core's to say, in its check, as for every file of the package.
// **Replace** is one change (`onReplace`); **Cancel** leaves everything as it was.

import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { viewAt, type SkinDoc, type ViewRef } from "../../model/skin-edit/document";
import { newPictureFile, replacePicture, viewName } from "../../model/skin-edit/pictures";
import { NO_PICTURE, pictureInOf, type PictureRightsIn } from "./pictureFile";
import { PictureInFields } from "./PictureInFields";

/** The dialog, for the view `view` of `doc`. */
export function ReplacePicture(p: {
  readonly doc: SkinDoc;
  readonly view: ViewRef;
  readonly rasterSize?: (file: File) => Promise<readonly [number, number]>;
  readonly onReplace: (doc: SkinDoc) => void;
  readonly onClose: () => void;
}) {
  const id = useId();
  const [fields, setFields] = useState<PictureRightsIn>(NO_PICTURE);
  const v = viewAt(p.doc, p.view);
  const picture = pictureInOf(fields);
  const replace = () => {
    if (picture === null) return;
    const file = newPictureFile(p.doc, p.view, picture.picture.format);
    p.onReplace(replacePicture(p.doc, p.view, file, picture.picture, picture));
    p.onClose();
  };
  return (
    <Dialog
      open
      onClose={p.onClose}
      title="Replace picture"
      description={`A new picture for ${v === undefined ? "the view" : viewName(v)}. Its shapes stay; the old picture's credit, licence, sources and terms are cleared.`}
      footer={
        <>
          <Button variant="outline" onClick={p.onClose}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={picture === null}>
            Replace
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        className="flex flex-col gap-3"
        data-replace-picture=""
        onSubmit={(e) => {
          e.preventDefault();
          replace();
        }}
      >
        <PictureInFields label="Picture" value={fields} onChange={setFields} rasterSize={p.rasterSize} />
      </form>
    </Dialog>
  );
}
