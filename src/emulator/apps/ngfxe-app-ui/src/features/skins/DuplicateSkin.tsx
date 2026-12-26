// SPDX-License-Identifier: MPL-2.0

// The Skins page's *Duplicate…*: a copy of a skin as one of the person's own, its name and id asked (the id
// offered: the original's with `-copy`); the core says whether it saved it — a refusal said under the id, an id of the
// person's own offering *Replace*. Why the primary waits, or what *Replace* overwrites, is said beside it at the foot,
// and a refusal is brought into sight, so a short window (a phone turned on its side) scrolls none of it away.

import { TriangleAlertIcon } from "lucide-react";
import { useEffect, useId, useState } from "react";

import type { SkinPackage } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { useApp, useAppStore } from "../../store/context";
import { idLooksRight, offeredId } from "../../model/skin/library";
import { sentence } from "../../shared/lib/text";

/** *Duplicate…*: a copy of a skin as one of the person's own, its name and id asked (the form made afresh for
 *  each skin asked about). */
export function DuplicateSkin({
  ask,
  taken,
  onClose,
  onCloseFocus,
}: {
  ask: { pkg: SkinPackage } | null;
  taken: readonly string[];
  onClose: () => void;
  /** Where the focus goes as it closes (the control that asked). */
  onCloseFocus: () => void;
}) {
  const pkg = ask?.pkg ?? null;
  return pkg === null ? null : (
    <DuplicateForm key={pkg.id} pkg={pkg} taken={taken} onClose={onClose} onCloseFocus={onCloseFocus} />
  );
}

/** An id of the person's own asked again: the core's words as a warning (a question, not an error), *Replace* beside
 *  the dismiss. */
function Taken({ words }: { words: string }) {
  return (
    <span className="inline-flex items-start gap-1 text-warning" data-skin-refusal="mine">
      <TriangleAlertIcon aria-hidden="true" className="mt-0.5 size-icon-xs shrink-0" />
      <span>
        <CodeWords>{sentence(words)}</CodeWords>
      </span>
    </span>
  );
}

function DuplicateForm({
  pkg,
  taken,
  onClose,
  onCloseFocus,
}: {
  pkg: SkinPackage;
  taken: readonly string[];
  onClose: () => void;
  onCloseFocus: () => void;
}) {
  const store = useAppStore();
  const refusal = useApp((s) => s.skinRefusal);
  const [title, setTitle] = useState(() => `${pkg.title} copy`);
  const [id, setId] = useState(() => offeredId(pkg.id, taken));
  const [busy, setBusy] = useState(false);
  const fid = useId();
  const close = () => {
    store.getState().clearSkinRefusal();
    onClose();
  };
  const save = async (replace: boolean) => {
    setBusy(true);
    const saved = await store.getState().duplicateSkin(pkg, id, title.trim(), replace);
    setBusy(false);
    if (saved) close();
  };
  const refused = refusal !== null && refusal.id === id ? refusal : null;
  const mine = refused?.mine === true;
  // the id's field brought into sight with the core's words under it, as they come
  const words = refused?.words;
  useEffect(() => {
    if (words === undefined) return;
    document.getElementById(`${fid}-id`)?.closest('[data-slot="form-field"]')?.scrollIntoView({ block: "nearest" });
  }, [words, fid]);
  // what the primary waits for, or what Replace overwrites, beside it
  const note = mine
    ? `Replace overwrites your skin \`${id}\`.`
    : busy
      ? null
      : title.trim() === ""
        ? "Duplicate needs a name."
        : id === ""
          ? "Duplicate needs an id."
          : idLooksRight(id)
            ? null
            : "Duplicate needs an id of lower-case letters, digits and hyphens.";
  return (
    <Dialog
      open
      grows="form"
      onClose={close}
      onCloseFocus={onCloseFocus}
      title="Duplicate skin"
      description={
        pkg.built_in
          ? "Adds a copy to My skins. Its pictures keep their credit and terms, also when exported."
          : "Adds a copy to My skins."
      }
      footerStart={
        note === null ? undefined : (
          <span data-skin-waits="">
            <CodeWords>{note}</CodeWords>
          </span>
        )
      }
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          {mine ? (
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => {
                void save(true);
              }}
            >
              Replace
            </Button>
          ) : (
            <Button type="submit" form={`${fid}-f`} disabled={busy || title.trim() === "" || !idLooksRight(id)}>
              Duplicate
            </Button>
          )}
        </>
      }
    >
      <form
        id={`${fid}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          void save(false);
        }}
      >
        <FormFields>
          <FormField label="Name">
            <Input
              id={`${fid}-title`}
              value={title}
              onChange={(e) => {
                setTitle(e.target.value);
              }}
            />
          </FormField>
          <FormField
            label="Id"
            help={mine ? <Taken words={refused.words} /> : "A folder name: lower-case letters, digits and hyphens."}
            error={
              refused === null || mine ? undefined : (
                <span data-skin-refusal="">
                  <CodeWords>{sentence(refused.words)}</CodeWords>
                </span>
              )
            }
          >
            <Input
              mono
              id={`${fid}-id`}
              value={id}
              onChange={(e) => {
                setId(e.target.value);
                store.getState().clearSkinRefusal();
              }}
            />
          </FormField>
        </FormFields>
      </form>
    </Dialog>
  );
}
