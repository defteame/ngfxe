// SPDX-License-Identifier: MPL-2.0
// *Save all…*: every file of a phone's flash image in one zip, with the one switch for what came with the phone, or that
// this image's can't be told apart.

import { useState } from "react";

import type { PhoneFiles } from "@ngfxe/fw-studio-client";
import { Button } from "@ngfxe/ui-kit/components/button";
import { ToggleRow } from "@ngfxe/ui-kit/components/form-row";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { count, human } from "../../model/format";
import { savedBy } from "../../model/phone";

export function SaveAll({
  files,
  open,
  onClose,
  onSave,
}: {
  files: PhoneFiles;
  open: boolean;
  onClose: () => void;
  onSave: (prebuilt: boolean) => void;
}) {
  const [on, setOn] = useState(true);
  const prebuilt = on || !files.prebuilt_known;
  const taken = savedBy(files.files, prebuilt);
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Save all files"
      description="In one zip, in the phone's folders."
      footerStart={
        <span className="tabular-nums">
          {taken.files === 0 ? "There is nothing to save." : `${count(taken.files, "file")} · ${human(taken.bytes)}`}
        </span>
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            disabled={taken.files === 0}
            onClick={() => {
              onSave(prebuilt);
              onClose();
            }}
          >
            Save…
          </Button>
        </>
      }
    >
      {files.prebuilt_known ? (
        <ToggleRow checked={on} onCheckedChange={setOn}>
          Include pre-built content
        </ToggleRow>
      ) : (
        <p className="text-note text-muted-foreground">Pre-built files can't be told apart in this image.</p>
      )}
    </Dialog>
  );
}
