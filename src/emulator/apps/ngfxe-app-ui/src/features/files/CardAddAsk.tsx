// SPDX-License-Identifier: MPL-2.0
// Files for the running phone's memory card: the card is under the phone's battery, so the phone is switched off, the
// files are put on the card as a card reader puts them, and the phone starts again from its own memory. The person is
// asked first.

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

import { CARD_ADD_GO, CARD_ADD_TITLE, CARD_ADD_WHY } from "../../model/files/words";
import { useApp, useAppStore } from "../../store/context";

export function CardAddAsk() {
  const store = useAppStore();
  const ask = useApp((s) => s.cardAsk);
  return (
    <AlertDialog
      open={ask !== null}
      onOpenChange={(open) => {
        if (!open) void store.getState().answerCardAsk(false);
      }}
    >
      <AlertDialogContent data-card-add-ask="">
        <AlertDialogHeader>
          <AlertDialogTitle>{CARD_ADD_TITLE}</AlertDialogTitle>
          <AlertDialogDescription>{CARD_ADD_WHY}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            data-card-add-go=""
            onClick={() => {
              void store.getState().answerCardAsk(true);
            }}
          >
            {CARD_ADD_GO}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
