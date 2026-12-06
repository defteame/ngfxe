// SPDX-License-Identifier: MPL-2.0
// A new picture's fields in a dialog that adds one (a picture look's front, a view) or replaces one: the file picked
// and read (`./pictureFile.ts`), its credit — asked, as the licence rule asks every picture's, and marked as needed —,
// its licence, source and terms.
// The dialog holds what they say (`PictureRightsIn`) and reads it as an operation's picture (`pictureInOf`).

import { useId } from "react";

import { Callout, Input, Label, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import { OFFERED_LICENCES } from "../../model/skin-edit/pictures";
import { FilePick } from "./FilePick";
import { pictureOf, type PictureRightsIn } from "./pictureFile";

export function PictureInFields({
  label,
  value,
  onChange,
  rasterSize,
}: {
  label: string;
  value: PictureRightsIn;
  onChange: (v: PictureRightsIn) => void;
  rasterSize?: ((file: File) => Promise<readonly [number, number]>) | undefined;
}) {
  const id = useId();
  const { picked } = value;
  return (
    <div className="flex flex-col gap-4" data-picture-in="">
      <div className="flex flex-col gap-1.5">
        <Label tone="muted">{label}</Label>
        <FilePick
          label={label}
          accept=".webp,.png,.jpg,.jpeg,.svg,image/webp,image/png,image/jpeg,image/svg+xml"
          chosen={picked?.name ?? null}
          onPick={(file) => {
            void pictureOf(file, rasterSize).then((p) => {
              onChange({ ...value, picked: p });
            });
          }}
        />
        {picked !== null && "picture" in picked ? (
          <p className="text-note text-muted-foreground" role="status">
            {picked.name}: {picked.picture.format === "svg" ? "a drawing" : "a photo"}, {String(picked.picture.size[0])}{" "}
            × {String(picked.picture.size[1])}
          </p>
        ) : null}
        {picked !== null && "error" in picked ? (
          <Callout variant="destructive" role="alert">
            {picked.name}: {picked.error}
          </Callout>
        ) : null}
      </div>
      <div className="grid grid-cols-2 gap-x-3 gap-y-4">
        {/* the one field a picture cannot be added without, marked so after its label */}
        <FormField label="Credit" optional="(needed)">
          <Input
            id={`${id}-credit`}
            aria-required="true"
            placeholder="Whose it is, with its year"
            value={value.credit}
            onChange={(e) => {
              onChange({ ...value, credit: e.target.value });
            }}
          />
        </FormField>
        <FormField label="Licence">
          <NativeSelect
            id={`${id}-licence`}
            width="full"
            value={value.licence}
            onChange={(e) => {
              onChange({ ...value, licence: e.target.value });
            }}
          >
            <NativeSelectOption value="">None given</NativeSelectOption>
            {OFFERED_LICENCES.map((l) => (
              <NativeSelectOption key={l} value={l}>
                {l}
              </NativeSelectOption>
            ))}
          </NativeSelect>
        </FormField>
      </div>
      <FormField label="Source">
        <Input
          id={`${id}-source`}
          placeholder="https://… where it was published"
          value={value.source}
          onChange={(e) => {
            onChange({ ...value, source: e.target.value });
          }}
        />
      </FormField>
      <FormField label="Terms">
        <Textarea
          id={`${id}-terms`}
          rows={2}
          value={value.terms}
          onChange={(e) => {
            onChange({ ...value, terms: e.target.value });
          }}
        />
      </FormField>
      <p className="text-note text-muted-foreground">
        To export a picture, give its credit, a licence that allows sharing (CC BY, CC BY-SA, CC0) and a source.
      </p>
    </div>
  );
}
