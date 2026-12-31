// SPDX-License-Identifier: MPL-2.0
// Home's card in the Android app alone: it is an early version and may run more slowly (`../../model/early/words.ts`).
// First of Home's notes, until its button closes it for good; the quick guide keeps the words.

import { InfoIcon } from "lucide-react";

import { host } from "../../core/env";
import { EARLY_CLOSE, EARLY_TITLE, EARLY_WORDS } from "../../model/early/words";
import { useApp, useAppStore } from "../../store/context";
import { HomeCard } from "./HomeCard";

/** Whether Home shows the card: in the Android app, until it is closed. */
export function useEarlyCard(): boolean {
  return !useApp((s) => s.earlyCardClosed) && host() === "android";
}

export function EarlyCard() {
  const store = useAppStore();
  if (!useEarlyCard()) return null;
  return (
    <HomeCard
      data-early-card=""
      head="ngfxe-early-h"
      icon={InfoIcon}
      close={EARLY_CLOSE}
      onClose={() => {
        store.getState().closeEarlyCard();
      }}
    >
      <span id="ngfxe-early-h" className="text-pretty text-foreground">
        {EARLY_TITLE}
      </span>
      <span className="text-pretty">{EARLY_WORDS}</span>
    </HomeCard>
  );
}
