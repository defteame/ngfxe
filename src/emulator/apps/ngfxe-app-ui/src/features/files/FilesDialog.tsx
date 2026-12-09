// SPDX-License-Identifier: MPL-2.0
// A stopped phone's files in a window over Home, as it was last kept: the browser in the dialog's body, its bar the
// dialog's foot.

import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";

import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";
import { FilesBrowser } from "./FilesBrowser";
import { FilesFoot } from "./FilesFoot";
import { hasFoot, useFiles } from "./useFiles";

function Window({ phone }: { phone: string }) {
  const f = useFiles(phone);
  return (
    <>
      <DialogBody>
        <div className="[--files-ground:var(--popover)]">
          <FilesBrowser f={f} />
        </div>
      </DialogBody>
      {hasFoot(f) ? (
        <DialogFooter>
          <div className="w-full">
            <FilesFoot f={f} />
          </div>
        </DialogFooter>
      ) : null}
    </>
  );
}

export function FilesDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.filesOpen);
  const name = useApp((s) => cardOf(s, open)?.name ?? "");
  const giveBack = useOpenerFocus(open !== null);
  return (
    <Dialog
      open={open !== null}
      onOpenChange={(o) => {
        if (!o) store.getState().showFiles(null);
      }}
    >
      <DialogContent
        layout="sections"
        size="reading"
        grows
        aria-describedby={undefined}
        onCloseAutoFocus={giveBack}
        data-files-dialog=""
      >
        <DialogHeader>
          <DialogTitle className="wrap-break-word">Content of {name}</DialogTitle>
        </DialogHeader>
        {open === null ? null : <Window key={open} phone={open} />}
      </DialogContent>
    </Dialog>
  );
}
