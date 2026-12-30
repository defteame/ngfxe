// SPDX-License-Identifier: MPL-2.0
// The running phone's status in the status bar: the DSP (LLE or HLE), the speed, the network (bars and cell name), the
// site's gateway while it fails a phone using it (`./RelayMeter.tsx`), the vibra and the sound, LIVE while this
// computer's camera or microphone is the phone's, and *Not saved*. The lights, the machine's time and its steps are the
// menu's Status section's. Each of the DSP, the speed, the network, the vibra and the sound is a button opening the menu
// section where it is set or shown in full, with a tooltip of its whole state; none moves as its value changes (tabular
// figures, a slot as wide as its widest), and none is a live region (a speed changing every second is not read out). A
// narrower window drops what the bar can do without, in order (`barShape`, then `../shell/useBarFit.ts`).

import { Fragment } from "react";

import { BarSep } from "../../chrome";
import type { DspMode } from "../../../core/types";
import type { BarShape } from "../../../shared/layout/shell";
import type { SteadyStatus } from "../../../model/status/pulse";
import type { SoundOut } from "../../../model/status/status";
import { useAskSigns } from "../panels/useAsks";
import { metersShown, type Meter, type MeterPlace, type MeterProps } from "../registry/meters";

/** The phone's status: the meters registered for `place` (`../registry/meters.tsx`); the desktop status bar's (`bar`)
 *  in `shape`, a rule between groups; the phone status line's (`line`) in a row with none. `sound`: where the phone's
 *  sound goes (the sound indicator's icon and words); `failed`: the phone has failed, so no speed; `meters`: the
 *  registrations (a test may add one). */
export function StatusItems({
  status,
  dsp,
  shape,
  sound = "on",
  failed = false,
  place = "bar",
  meters,
}: {
  status: SteadyStatus;
  dsp: DspMode;
  shape: BarShape;
  sound?: SoundOut;
  failed?: boolean;
  place?: MeterPlace;
  meters?: readonly Meter[];
}) {
  const asks = useAskSigns();
  const props: MeterProps = { status, dsp, shape, sound, place, asks, failed };
  const shown = metersShown(props, meters);
  return (
    <div className="flex shrink-0 items-center gap-0.5" role="group" aria-label="The phone's status" data-meters="">
      {shown.map((m, i) => (
        <Fragment key={m.id}>
          {place !== "line" && i > 0 && shown[i - 1]?.group !== m.group ? <BarSep /> : null}
          <m.View {...props} />
        </Fragment>
      ))}
    </div>
  );
}
