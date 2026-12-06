// SPDX-License-Identifier: MPL-2.0
// The editor's *Save a copy…*: the skin as the editor holds it saved as one of the person's own, its title and id asked
// as the Skins page's *Duplicate* asks them (the id offered: the skin's with `-copy`; for a built-in skin, the one its
// draft is kept under, which the save then takes with it). The core's refusal shows as the id's error, its ids in the
// code's face; an id of one of the person's own skins offers *Replace*. Once saved, the editor goes on with the copy
// (`./save.ts`).

import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { idLooksRight, offeredId } from "../../model/skin/library";
import { useApp } from "../../store/context";
import { dashes } from "../../shared/lib/text";
import { useSaves } from "./save";
import { docNow, useSession } from "./session";

/** No package listed. */
const NONE: readonly { id: string; built_in: boolean }[] = [];

/** *Save a copy…*, asked while `open` (the form made afresh each time it opens). */
export function SaveCopy({ open, onClose }: { open: boolean; onClose: () => void }) {
  return open ? <SaveCopyForm onClose={onClose} /> : null;
}

function SaveCopyForm({ onClose }: { onClose: () => void }) {
  const { saveCopy } = useSaves();
  const pkg = useSession((s) => s.pkg);
  const draft = useSession((s) => s.draft);
  const m = useSession(docNow).manifest;
  const listed = useApp((s) => s.skins?.packages ?? NONE);
  const [title, setTitle] = useState(() => `${m.title} copy`);
  const [id, setId] = useState(() =>
    pkg.built_in
      ? draft
      : offeredId(
          pkg.id,
          listed.map((p) => p.id),
        ),
  );
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<{ id: string; words: string } | null>(null);
  const fid = useId();
  // an id of one of the person's own packages: asked again, it is replaced
  const mine = refused !== null && refused.id === id && listed.some((p) => p.id === id && !p.built_in);
  const save = async (replace: boolean) => {
    setBusy(true);
    const words = await saveCopy(id, title.trim(), replace);
    setBusy(false);
    if (words === null) onClose();
    else setRefused({ id, words });
  };
  // the core's refusal of the id typed, in its words
  const error = refused !== null && refused.id === id ? <CodeWords>{refused.words}</CodeWords> : undefined;
  return (
    <Dialog
      open
      onClose={onClose}
      title="Save a copy"
      description={`Saves ${dashes(m.title)}, with your changes, as a new skin in My skins.${
        pkg.built_in ? " Its pictures keep their credit and terms, also when exported." : ""
      }`}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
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
              Save a copy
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
          <FormField label="Title">
            <Input
              id={`${fid}-title`}
              value={title}
              onChange={(e) => {
                setTitle(e.target.value);
              }}
            />
          </FormField>
          <FormField label="Id" help="A folder name: lower-case letters, digits and hyphens." error={error}>
            <Input
              mono
              id={`${fid}-id`}
              value={id}
              onChange={(e) => {
                setId(e.target.value);
                setRefused(null);
              }}
            />
          </FormField>
        </FormFields>
      </form>
    </Dialog>
  );
}
