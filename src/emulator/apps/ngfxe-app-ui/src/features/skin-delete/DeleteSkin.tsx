// SPDX-License-Identifier: MPL-2.0

// A skin's *Delete…* (the Skins page, a phone's Configuration › Look): the skin and its draft deleted, asked first; an
// export offered before.

import { useState } from "react";

import type { SkinPackage } from "@ngfxe/core";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";

import { useAppStore } from "../../store/context";
import { dashes } from "../../shared/lib/text";

/** *Delete…*: `picker`, whether the host's picker asks where the offered export goes. */
export function DeleteSkin({
  ask,
  picker,
  onClose,
  onCloseFocus,
}: {
  ask: { pkg: Pick<SkinPackage, "id" | "title"> } | null;
  picker: boolean;
  onClose: () => void;
  /** Gives the keyboard back as it closes (to the control that asked, or the page's head where the skin went), told of
   *  its closing as `useOpenerFocus` is. */
  onCloseFocus: (e: Event) => void;
}) {
  const store = useAppStore();
  // the skin asked about, kept while the question closes
  const [pkg, setShown] = useState<Pick<SkinPackage, "id" | "title"> | null>(null);
  if (ask !== null && ask.pkg !== pkg) setShown(ask.pkg);
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
    >
      <AlertDialogContent
        onCloseAutoFocus={(e) => {
          onCloseFocus(e);
          e.preventDefault();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>Delete this skin?</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex flex-col gap-2">
              <strong className="font-strong break-words text-foreground" data-skin-asked="">
                {pkg === null ? "" : dashes(pkg.title)}
              </strong>
              <p>Deletes the skin and its draft. Phones using it go back to their default skin.</p>
              <p>
                <TextLink tone="action" asChild>
                  <button
                    type="button"
                    data-skin-export=""
                    onClick={() => {
                      // a skin deleted is one of the person's own
                      if (pkg !== null) store.getState().exportSkin({ id: pkg.id, built_in: false, files: [] });
                    }}
                  >
                    {picker ? "Export a copy first…" : "Export a copy first"}
                  </button>
                </TextLink>
              </p>
            </div>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              if (pkg !== null) store.getState().deleteSkin(pkg.id);
            }}
          >
            Delete it
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
