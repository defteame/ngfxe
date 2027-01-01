// SPDX-License-Identifier: MPL-2.0
// Home's card in the Android app alone: phones may run more slowly there (`../../model/speed/words.ts`).
// First of Home's notes, until its button closes it for good; the quick guide keeps the words.

import { InfoIcon } from "lucide-react";

import { host } from "../../core/env";
import { SPEED_CLOSE, SPEED_TITLE, SPEED_WORDS } from "../../model/speed/words";
import { useApp, useAppStore } from "../../store/context";
import { HomeCard } from "./HomeCard";

/** Whether Home shows the card: in the Android app, until it is closed. */
export function useSpeedCard(): boolean {
  return !useApp((s) => s.speedCardClosed) && host() === "android";
}

export function SpeedCard() {
  const store = useAppStore();
  if (!useSpeedCard()) return null;
  return (
    <HomeCard
      data-speed-card=""
      head="ngfxe-speed-h"
      icon={InfoIcon}
      close={SPEED_CLOSE}
      onClose={() => {
        store.getState().closeSpeedCard();
      }}
    >
      <span id="ngfxe-speed-h" className="text-pretty text-foreground">
        {SPEED_TITLE}
      </span>
      <span className="text-pretty">{SPEED_WORDS}</span>
    </HomeCard>
  );
}
