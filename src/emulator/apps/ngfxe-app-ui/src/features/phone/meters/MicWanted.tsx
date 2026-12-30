// SPDX-License-Identifier: MPL-2.0
// The microphone the phone wants and has not got (`../panels/useAsks.ts`), a sign of the phone's bar for as long as that
// is so: what is said of it folds into this sign, and a press says it again.

import { MicOffIcon } from "lucide-react";

import type { AskSign } from "../panels/useAsks";
import { MeterItem, TONE } from "./MeterItem";

export function MicWanted({ ask }: { ask: AskSign }) {
  return (
    <MeterItem said={ask.title} opens="config" again={ask.folded ? ["mic"] : []} data-mic-wanted="">
      <span className={`inline-flex ${TONE.warn}`}>
        <MicOffIcon aria-hidden="true" />
      </span>
    </MeterItem>
  );
}
