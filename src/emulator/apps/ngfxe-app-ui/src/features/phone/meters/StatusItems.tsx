// SPDX-License-Identifier: MPL-2.0
// The running phone's status in the status bar: the DSP (LLE or HLE), the speed, the network (bars and cell name), the
// site's gateway while it fails a phone using it (`./RelayMeter.tsx`), the screen light, keypad light, vibra and sound,
// LIVE while this computer's camera or microphone is the phone's, and the machine's time and steps. Each of the first
// seven is a button opening the menu section where it is set or shown in full, with a tooltip of its whole state; none
// moves as its value changes (tabular figures, a slot as wide as its widest), and none is a live region (a speed
// changing every second is not read out). A narrower window drops what the bar can do without, in order (`barShape`,
// then `../shell/useBarFit.ts`).

import { Fragment } from "react";

import { slotsIn } from "@ngfxe/ui-kit/registry";
import { cn } from "@ngfxe/ui-kit/utils";
import { BarSep } from "../../chrome";
import type { DspMode } from "../../../core/types";
import type { BarShape } from "../../../shared/layout/shell";
import type { SteadyStatus } from "../../../model/status/pulse";
import type { SoundOut } from "../../../model/status/status";
import { METERS, type Meter, type MeterPlace, type MeterProps } from "../registry/meters";

/** A sideways window's card, two to a row: the speed and the network over the sound and the time, each in its own
 *  cell whatever else shows (a failing gateway, LIVE), which follows in the rows under them. */
const CELLS: Readonly<Record<string, string>> = {
  speed: "row-start-1 col-start-1",
  network: "row-start-1 col-start-2",
  sound: "row-start-2 col-start-1",
  clock: "row-start-2 col-start-2",
};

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
  column = false,
  meters = METERS,
}: {
  status: SteadyStatus;
  dsp: DspMode;
  shape: BarShape;
  sound?: SoundOut;
  failed?: boolean;
  place?: MeterPlace;
  /** A compact cluster two to a row (the status over the controls on a sideways phone's window). */
  column?: boolean;
  meters?: readonly Meter[];
}) {
  const props: MeterProps = { status, dsp, shape, sound, place, failed };
  const shown = slotsIn(place, meters).filter((m) => m.shows?.(props) ?? true);
  return (
    <div
      className={cn(
        "shrink-0",
        // packed two to a row (speed and network, sound and time, each in its cell: `CELLS`), each column's meters
        // aligned at one edge, a narrower one floated in the card's middle
        column
          ? "grid grid-cols-[repeat(2,auto)] items-center justify-end justify-items-start gap-x-0.5 [&>[data-sep]]:hidden"
          : "flex items-center gap-0.5",
      )}
      role="group"
      aria-label="The phone's status"
      data-meters=""
    >
      {shown.map((m, i) =>
        column ? (
          <div key={m.id} className={CELLS[m.id]} data-cell={m.id}>
            <m.View {...props} />
          </div>
        ) : (
          <Fragment key={m.id}>
            {place !== "line" && i > 0 && shown[i - 1]?.group !== m.group ? <BarSep /> : null}
            <m.View {...props} />
          </Fragment>
        ),
      )}
    </div>
  );
}
