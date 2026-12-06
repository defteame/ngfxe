// SPDX-License-Identifier: MPL-2.0
// The DSP in the status bar: LLE or HLE.

import { CpuIcon } from "lucide-react";
import { memo } from "react";

import type { DspMode } from "../../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { dspWords } from "../../../model/status/meterWords";
import { MeterItem, TONE } from "./MeterItem";

/** The DSP: a chip and *LLE* for the phone's own code (the default, no warning), *HLE* for the stand-in, in the bar's
 *  plain tone. Opens Configuration, where it is chosen. */
export const DspMeter = memo(function DspMeter({ dsp, words }: { dsp: DspMode; words: boolean }) {
  return (
    <MeterItem said={`DSP: ${dspWords(dsp)}`} opens="config" data-dsp={dsp}>
      <CpuIcon aria-hidden="true" />
      {words ? <span className={cn("font-medium", TONE.text)}>{dspWords(dsp)}</span> : null}
    </MeterItem>
  );
});
