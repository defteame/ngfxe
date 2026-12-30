// SPDX-License-Identifier: MPL-2.0
// The camera the phone wants and has not got (`../panels/useAsks.ts`), a sign of the phone's bar for as long as that is
// so: what is said of it folds into this sign, and a press says it again.

import { CameraOffIcon } from "lucide-react";

import type { AskSign } from "../panels/useAsks";
import { MeterItem, TONE } from "./MeterItem";

export function CameraWanted({ ask }: { ask: AskSign }) {
  return (
    <MeterItem said={ask.title} opens="config" again={ask.folded ? "camera" : null} data-camera-wanted="">
      <span className={`inline-flex ${TONE.warn}`}>
        <CameraOffIcon aria-hidden="true" />
      </span>
    </MeterItem>
  );
}
