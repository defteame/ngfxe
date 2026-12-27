// SPDX-License-Identifier: MPL-2.0
// *New folder…* on a phone's memory card, and among a person's own files in the memory of a phone whose drives are reached:
// the folder's name is asked. Over a link the phone stays on. Else the card is changed as it lies under the phone's battery,
// so a running phone is switched off for it and starts again, which the question says.

import { FolderPlusIcon } from "lucide-react";
import { useId, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { PhoneFolder } from "../../core/types";
import { folderNameWrong } from "../../model/files/folders";
import { CARD_FOLDER_GO, CARD_FOLDER_WHY, NEW_FOLDER } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import type { Files } from "./useFiles";

/** *New folder…* in the folder `into` of the card. */
export function NewFolder({ f, into }: { f: Files; into: PhoneFolder }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        variant="secondary"
        size="sm"
        disabled={f.cardBusy}
        data-new-folder=""
        onClick={() => {
          setOpen(true);
        }}
      >
        <FolderPlusIcon /> {NEW_FOLDER}
      </Button>
      {open ? (
        <NewFolderForm
          f={f}
          into={into}
          onClose={() => {
            setOpen(false);
          }}
        />
      ) : null}
    </>
  );
}

function NewFolderForm({ f, into, onClose }: { f: Files; into: PhoneFolder; onClose: () => void }) {
  const store = useAppStore();
  const [name, setName] = useState("");
  const fid = useId();
  const off = f.running && !f.reached;
  // what is there by now, whatever a search or a filter leaves of it
  const wrong = folderNameWrong(name, f.taken);
  return (
    <Dialog
      open
      onClose={onClose}
      title="New folder"
      description={off ? CARD_FOLDER_WHY : `In ${into.folder.join(" › ")}.`}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            form={`${fid}-f`}
            disabled={name.trim() === "" || wrong !== null || f.cardBusy}
            data-new-folder-go=""
          >
            {off ? CARD_FOLDER_GO : "Create"}
          </Button>
        </>
      }
    >
      <form
        id={`${fid}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim() === "" || wrong !== null) return;
          onClose();
          void store.getState().makeFolder(into, name.trim(), f.phone);
        }}
      >
        <FormFields>
          <FormField label="Name" error={wrong ?? undefined}>
            <Input
              id={`${fid}-name`}
              value={name}
              autoComplete="off"
              data-new-folder-name=""
              onChange={(e) => {
                setName(e.target.value);
              }}
            />
          </FormField>
        </FormFields>
      </form>
    </Dialog>
  );
}
