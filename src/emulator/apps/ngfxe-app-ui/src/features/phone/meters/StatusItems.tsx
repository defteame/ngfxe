// SPDX-License-Identifier: MPL-2.0
// The running phone's status in the status bar: the DSP (LLE or HLE), the speed, the network (bars and cell name), the
// site's gateway while it fails a phone using it (`./RelayMeter.tsx`), LIVE while this computer's camera or
// microphone is the phone's, and *Not saved*. The lights, the vibra, the sound, the machine's time and its steps are the
// menu's Status section's. Each of the DSP, the speed and the network is a button opening the menu section where it is
// set or shown in full, with a tooltip of its whole state; none moves another as its value changes (the speed stands at
// the group's free end), and none is a live region (a speed changing every second is not read out). A narrower window
// drops what the bar can do without, in order (`barShape`, then `../shell/useBarFit.ts`).

import type { DspMode } from "../../../core/types";
import type { BarShape } from "../../../shared/layout/shell";
import type { SteadyStatus } from "../../../model/status/pulse";
import { relayFails } from "../../../model/status/relayWords";
import { useApp } from "../../../store/context";
import { useAskSigns } from "../panels/useAsks";
import { metersShown, type Meter, type MeterPlace, type MeterProps } from "../registry/meters";

/** The phone's status: the meters registered for `place` (`../registry/meters.tsx`), the desktop status bar's (`bar`) or
 *  the phone status line's (`line`), in `shape`: one after the other, one gap apart, with no rule among them.
 *  `failed`: the phone has failed, so no speed; `meters`: the registrations (a test may add one). */
export function StatusItems({
  status,
  dsp,
  shape,
  failed = false,
  place = "bar",
  meters,
}: {
  status: SteadyStatus;
  dsp: DspMode;
  shape: BarShape;
  failed?: boolean;
  place?: MeterPlace;
  meters?: readonly Meter[];
}) {
  const asks = useAskSigns();
  const relay = useApp((s) => relayFails(status.internet, s.gateway?.health ?? null));
  const props: MeterProps = { status, dsp, shape, place, asks, relay, failed };
  const shown = metersShown(props, meters);
  return (
    <div className="flex shrink-0 items-center" role="group" aria-label="The phone's status" data-meters="">
      {shown.map((m) => (
        <m.View key={m.id} {...props} />
      ))}
    </div>
  );
}
