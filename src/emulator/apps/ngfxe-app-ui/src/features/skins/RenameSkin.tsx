// SPDX-License-Identifier: MPL-2.0

// The Skins page's *Rename…*: a skin's name changed, its id kept; a refusal said under the name.

import { useId, useState } from "react";

import type { SkinPackage } from "@ngfxe/core";
import { Button } from "@ngfxe/ui-kit/components/button";
import { CodeWords } from "@ngfxe/ui-kit/components/code-words";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { useApp, useAppStore } from "../../store/context";

/** *Rename…*: a skin's name changed, its id kept. */
export function RenameSkin({
  ask,
  onClose,
  onCloseFocus,
}: {
  ask: { pkg: SkinPackage } | null;
  onClose: () => void;
  /** Where the focus goes as it closes (the control that asked). */
  onCloseFocus: () => void;
}) {
  const pkg = ask?.pkg ?? null;
  return pkg === null ? null : <RenameForm key={pkg.id} pkg={pkg} onClose={onClose} onCloseFocus={onCloseFocus} />;
}

function RenameForm({
  pkg,
  onClose,
  onCloseFocus,
}: {
  pkg: SkinPackage;
  onClose: () => void;
  onCloseFocus: () => void;
}) {
  const store = useAppStore();
  const refusal = useApp((s) => s.skinRefusal);
  const [title, setTitle] = useState(() => pkg.title);
  const fid = useId();
  const close = () => {
    store.getState().clearSkinRefusal();
    onClose();
  };
  return (
    <Dialog
      open
      grows="form"
      onClose={close}
      onCloseFocus={onCloseFocus}
      title="Rename skin"
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" form={`${fid}-f`} disabled={title.trim() === ""}>
            Rename
          </Button>
        </>
      }
    >
      <form
        id={`${fid}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          void store
            .getState()
            .renameSkin(pkg.id, title.trim())
            .then((saved) => {
              if (saved) close();
            });
        }}
      >
        <FormFields>
          <FormField
            label="Name"
            error={
              refusal !== null && refusal.id === pkg.id ? (
                <span data-skin-refusal="">
                  <CodeWords>{refusal.words}</CodeWords>
                </span>
              ) : undefined
            }
          >
            <Input
              id={`${fid}-title`}
              value={title}
              onChange={(e) => {
                setTitle(e.target.value);
                store.getState().clearSkinRefusal();
              }}
            />
          </FormField>
        </FormFields>
      </form>
    </Dialog>
  );
}
