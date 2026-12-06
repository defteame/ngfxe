// SPDX-License-Identifier: MPL-2.0

// The Skins page's draft *Discard…*, asked first.

import { useState } from "react";

import type { SkinDraft } from "@ngfxe/core";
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

import { useAppStore } from "../../store/context";
import { dashes } from "../../shared/lib/text";

/** A draft's *Discard…*, asked first. */
export function DiscardDraft({
  ask,
  onClose,
  onCloseFocus,
}: {
  ask: { draft: SkinDraft } | null;
  onClose: () => void;
  /** Where the focus goes as it closes (the control that asked, or the page's head where the draft went). */
  onCloseFocus: () => void;
}) {
  const store = useAppStore();
  // the draft asked about, kept while the question closes
  const [draft, setShown] = useState<SkinDraft | null>(null);
  if (ask !== null && ask.draft !== draft) setShown(ask.draft);
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
    >
      <AlertDialogContent
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          onCloseFocus();
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>Discard this draft?</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex flex-col gap-2">
              <strong className="font-strong break-words text-foreground" data-skin-asked="">
                {draft === null ? "" : dashes(draft.title)}
              </strong>
              <p>Its unsaved changes are lost. The saved skin stays as it is.</p>
            </div>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              if (draft !== null) store.getState().discardSkinDraft(draft.id);
            }}
          >
            Discard it
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
