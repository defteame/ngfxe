// SPDX-License-Identifier: MPL-2.0
// What is asked before files go on a phone's memory card, over any page. The card is under the phone's battery, so a running
// phone is switched off, the files are put on the card as a card reader puts them, and the phone starts again from its own
// memory: the person is asked first. Where no card is in, that is said, with the way to put one in.

import { useState } from "react";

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

import {
  CARD_ADD_GO,
  CARD_ADD_TITLE,
  CARD_ADD_WHY,
  CARD_TITLE,
  NO_CARD_TITLE,
  NO_CARD_WHY,
} from "../../model/files/words";
import { useApp, useAppStore } from "../../store/context";

const ADD = { title: CARD_ADD_TITLE, why: CARD_ADD_WHY, go: CARD_ADD_GO } as const;
const NONE = { title: NO_CARD_TITLE, why: NO_CARD_WHY, go: `${CARD_TITLE}…` } as const;

export function CardAsks() {
  const store = useAppStore();
  const asks = useApp((s) => s.cardAsk !== null);
  const none = useApp((s) => s.cardMissing !== null);
  // what was asked, while the dialog closes
  const [last, setLast] = useState<typeof ADD | typeof NONE>(ADD);
  const now = none ? NONE : asks ? ADD : last;
  if (now !== last) setLast(now);
  const answer = (go: boolean) => {
    if (now === NONE) store.getState().answerCardMissing(go);
    else void store.getState().answerCardAsk(go);
  };
  return (
    <AlertDialog
      open={asks || none}
      onOpenChange={(open) => {
        if (!open) answer(false);
      }}
    >
      <AlertDialogContent {...(now === NONE ? { "data-card-none-ask": "" } : { "data-card-add-ask": "" })}>
        <AlertDialogHeader>
          <AlertDialogTitle>{now.title}</AlertDialogTitle>
          <AlertDialogDescription>{now.why}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction
            {...(now === NONE ? { "data-card-put-in": "" } : { "data-card-add-go": "" })}
            onClick={() => {
              answer(true);
            }}
          >
            {now.go}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
