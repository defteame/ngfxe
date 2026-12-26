// SPDX-License-Identifier: MPL-2.0

// The Skins page's *New skin…*: a skin of the person's own made from nothing, asking only what it needs: its name (one
// offered from the phone it fits, as *Duplicate…* offers one, until the person types their own), the phone it fits
// (the phones the app knows, as Home names them), and how it starts, from a photo of the phone's front (a picture file,
// read here: `../../model/skin-edit/pictureRead.ts`) or with the phone drawn in colours. *Create* waits for what is
// missing, said where it is missing (a name, or the photo) and beside it at the foot, so a short window (a phone turned
// on its side) scrolls neither away. The core makes it and the editor opens it, to place the keys on the photo or to
// set the colours (`../../model/skin/newSkin.ts`); a refusal is said in the core's words, brought into sight, and
// nothing is made.

import { useEffect, useId, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { FilePick } from "@ngfxe/ui-kit/components/file-pick";
import { Callout, Input, Label } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { RadioCard, RadioCards } from "@ngfxe/ui-kit/components/radio-card";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { pictureOf, type Picked } from "../../model/skin-edit/pictureRead";
import { newSkinTitleRefusal, type NewSkinIn } from "../../model/skin/newSkin";

/** A phone a new skin may fit: its type designator and its name as Home says it (`Nokia 6220 (RH-20)`). */
export interface NewSkinPhone {
  readonly product: string;
  readonly name: string;
}

/** The picture files a photo may be. */
const ACCEPT = ".webp,.png,.jpg,.jpeg,.svg,image/webp,image/png,image/jpeg,image/svg+xml";

/** *New skin…*, while asked (`open`): `phones` those it may fit, `onMake` the page's (null once made and opened, else
 *  the core's words why not). */
export function NewSkin({
  open,
  phones,
  onMake,
  onClose,
  onCloseFocus,
}: {
  open: boolean;
  phones: readonly NewSkinPhone[];
  onMake: (n: NewSkinIn) => Promise<string | null>;
  onClose: () => void;
  /** Where the focus goes as it closes (the control that asked). */
  onCloseFocus: () => void;
}) {
  // the form made afresh each time it is asked
  return open ? <NewSkinForm phones={phones} onMake={onMake} onClose={onClose} onCloseFocus={onCloseFocus} /> : null;
}

function NewSkinForm({
  phones,
  onMake,
  onClose,
  onCloseFocus,
}: {
  phones: readonly NewSkinPhone[];
  onMake: (n: NewSkinIn) => Promise<string | null>;
  onClose: () => void;
  onCloseFocus: () => void;
}) {
  const fid = useId();
  // the name typed, null while the one offered stands
  const [typed, setTyped] = useState<string | null>(null);
  const [product, setProduct] = useState(() => phones[0]?.product ?? "");
  const [start, setStart] = useState<"photo" | "colours">("photo");
  const [picked, setPicked] = useState<Picked | null>(null);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const shown = phones.find((p) => p.product === product)?.name;
  const title = typed ?? (shown === undefined ? "My skin" : `My ${shown.replace(/ \([^)]*\)$/, "")}`);
  const titleRefused = newSkinTitleRefusal(title);
  const photo = picked !== null && "picture" in picked ? picked.picture : null;
  const ready = !busy && titleRefused === null && product !== "" && (start === "colours" || photo !== null);
  // what Create waits for, beside it
  const waits = busy
    ? null
    : titleRefused !== null
      ? title.trim() === ""
        ? "Create needs a name."
        : titleRefused
      : product === ""
        ? "Create needs the phone it fits."
        : start === "photo" && photo === null
          ? "Create needs a photo."
          : null;
  // the core's refusal brought into sight as it comes
  const refusal = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (refused !== null) refusal.current?.scrollIntoView({ block: "nearest" });
  }, [refused]);
  const make = async () => {
    if (!ready) return;
    setBusy(true);
    setRefused(null);
    const words = await onMake({
      title,
      product,
      start: start === "photo" && photo !== null ? { kind: "photo", picture: photo } : { kind: "colours" },
    });
    setBusy(false);
    if (words === null) onClose();
    else setRefused(words);
  };
  return (
    <Dialog
      open
      grows="form"
      onClose={onClose}
      onCloseFocus={onCloseFocus}
      title="New skin"
      description="Adds a skin of your own to My skins and opens it in the editor."
      footerStart={waits === null ? undefined : <span data-skin-waits="">{waits}</span>}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button type="submit" form={`${fid}-f`} disabled={!ready}>
            Create
          </Button>
        </>
      }
    >
      <form
        id={`${fid}-f`}
        data-skin-new-form=""
        onSubmit={(e) => {
          e.preventDefault();
          void make();
        }}
      >
        <FormFields>
          <FormField label="Name" error={titleRefused ?? undefined}>
            <Input
              id={`${fid}-title`}
              value={title}
              onChange={(e) => {
                setTyped(e.target.value);
                setRefused(null);
              }}
            />
          </FormField>
          <FormField label="Phone" help="The phone it fits.">
            <NativeSelect
              id={`${fid}-phone`}
              width="full"
              value={product}
              onChange={(e) => {
                setProduct(e.target.value);
                setRefused(null);
              }}
            >
              {phones.map((p) => (
                <NativeSelectOption key={p.product} value={p.product}>
                  {p.name}
                </NativeSelectOption>
              ))}
            </NativeSelect>
          </FormField>
          <div className="flex min-w-0 flex-col gap-1.5">
            <Label id={`${fid}-start`} tone="muted">
              Start from
            </Label>
            <RadioCards
              aria-labelledby={`${fid}-start`}
              value={start}
              onValueChange={(v) => {
                setStart(v === "colours" ? "colours" : "photo");
                setRefused(null);
              }}
            >
              <RadioCard
                value="photo"
                title="A photo"
                note="A picture of the phone's front: you place its keys on it."
              />
              <RadioCard value="colours" title="Colours only" note="The phone drawn in colours you choose." />
            </RadioCards>
          </div>
          {start === "photo" ? (
            <FormField
              label="Photo"
              help={
                photo !== null && picked !== null ? (
                  <span role="status">
                    {picked.name}: {photo.format === "svg" ? "a drawing" : "a photo"}, {String(photo.size[0])} ×{" "}
                    {String(photo.size[1])}
                  </span>
                ) : (
                  // why Create waits, while it does
                  "Needed to create it: WebP, PNG or JPEG, or an SVG drawing."
                )
              }
              error={picked !== null && "error" in picked ? `${picked.name}: ${picked.error}` : undefined}
            >
              <FilePick
                file={picked === null ? null : { name: picked.name, size: photo?.bytes.length ?? 0 }}
                accept={ACCEPT}
                inputLabel="Photo"
                onPick={(file) => {
                  setRefused(null);
                  void pictureOf(file).then(setPicked);
                }}
              />
            </FormField>
          ) : null}
          {refused === null ? null : (
            <Callout ref={refusal} variant="destructive" role="alert" data-skin-refusal="">
              <CodeWords>{refused}</CodeWords>
            </Callout>
          )}
        </FormFields>
      </form>
    </Dialog>
  );
}
