// SPDX-License-Identifier: MPL-2.0
// The running phone's status meters, one registration each (`docs/architecture/ui.md#how-to-add`; the kit's registry
// slots): what draws it, the places it stands in (the desktop's status bar, `bar`; the phone's status line, `line`, its
// meters a finger's 44 px), its group (a rule between groups) and whether it shows now. `../meters/StatusItems.tsx`
// lays a place's meters out; a meter added here is in every place it names.

import type { Slot } from "@ngfxe/ui-kit/registry";
import type { DspMode } from "../../../core/types";
import type { SteadyStatus } from "../../../model/status/pulse";
import type { SoundOut } from "../../../model/status/status";
import { notKept } from "../../../model/status/storageWords";
import type { BarShape } from "../../../shared/layout/shell";
import { useApp } from "../../../store/context";
import { Clock } from "../meters/Clock";
import { DspMeter } from "../meters/DspMeter";
import { Indicators } from "../meters/Indicators";
import { LiveLamps } from "../meters/LiveLamps";
import { LivePill } from "../meters/LivePill";
import { NetworkMeter } from "../meters/NetworkMeter";
import { NotKeptMark } from "../meters/NotKeptMark";
import { RelayMeter } from "../meters/RelayMeter";
import { SpeedMeter } from "../meters/SpeedMeter";

/** Where a meter stands: the desktop's status bar or the phone's status line. */
export type MeterPlace = "bar" | "line";

/** What a meter is drawn from: the phone's status, the DSP, the place's room, where the sound goes, the place itself,
 *  and whether the phone has failed. What moves with every report (the speed, the time, the steps) its meter asks the
 *  store for. */
export interface MeterProps {
  status: SteadyStatus;
  dsp: DspMode;
  shape: BarShape;
  sound: SoundOut;
  place: MeterPlace;
  /** The phone has failed: nothing of it runs. */
  failed: boolean;
}

/** This device's camera or microphone is the phone's now. */
const liveNow = ({ status }: Pick<MeterProps, "status">) => status.live_camera !== null || status.live_mic !== null;

/** The running phone isn't being saved now. */
const unsavedNow = ({ status }: Pick<MeterProps, "status">) => notKept(status) !== "";

/** On a phone's narrow bar (no room for the cell's name) the network and sound give way to the camera and microphone
 *  lamps while either is in use, and to *Not saved*: the speed and what is live or wrong first, on one line. */
const roomBeside = (p: MeterProps) => p.place !== "line" || p.shape.cell || !(liveNow(p) || unsavedNow(p));

/** Where not even the network has room beside the controls, the speed gives way to what is live or wrong too. A failed
 *  phone has none: its last figure would look as if it ran on. */
const speedBeside = (p: MeterProps) => !p.failed && (p.shape.network || !(liveNow(p) || unsavedNow(p)));

/** A meter's registration: the kit's slot, its group, and whether it shows now (none: always). */
export type Meter = Slot<MeterPlace, MeterProps> & {
  group: "machine" | "lamps" | "live" | "clock";
  shows?: (p: MeterProps) => boolean;
};

/** An indicator's lamp alone (one constant list each, so the meter renders only when what it shows changes). */
const LAMPS = { light: ["light"], keys: ["keys"], vibra: ["vibra"], sound: ["sound"] } as const;

function Dsp({ dsp, shape }: MeterProps) {
  return <DspMeter dsp={dsp} words={shape.words} />;
}
function Speed({ status, shape }: MeterProps) {
  return <SpeedMeter paused={status.paused} fast={status.fast} words={shape.words} />;
}
function Network({ status, shape }: MeterProps) {
  return <NetworkMeter status={status} cell={shape.cell} />;
}
function Relay({ status, shape }: MeterProps) {
  return <RelayMeter status={status} words={shape.words} />;
}
function Light({ status, shape, sound }: MeterProps) {
  return <Indicators status={status} levels={shape.levels} out={sound} only={LAMPS.light} />;
}
function Keys({ status, shape, sound }: MeterProps) {
  return <Indicators status={status} levels={shape.levels} out={sound} only={LAMPS.keys} />;
}
function Vibra({ status, shape, sound }: MeterProps) {
  return <Indicators status={status} levels={shape.levels} out={sound} only={LAMPS.vibra} />;
}
function Sound({ status, shape, sound }: MeterProps) {
  return <Indicators status={status} levels={shape.levels} out={sound} only={LAMPS.sound} />;
}
function Live({ status, shape }: MeterProps) {
  return <LivePill camera={status.live_camera} mic={status.live_mic} words={shape.live} />;
}
function Lamps({ status }: MeterProps) {
  return <LiveLamps camera={status.live_camera} mic={status.live_mic} />;
}
function NotKept({ status }: MeterProps) {
  return <NotKeptMark status={status} />;
}
function Time({ shape }: MeterProps) {
  const ms = useApp((s) => s.pulse.guest_ms);
  const count = useApp((s) => s.pulse.steps);
  return <Clock ms={ms} count={count} steps={shape.steps} />;
}

/** The meters, in order. */
export const METERS: readonly Meter[] = [
  { id: "dsp", group: "machine", at: ["bar"], View: Dsp },
  { id: "speed", group: "machine", at: ["bar", "line"], View: Speed, shows: speedBeside },
  {
    id: "network",
    group: "machine",
    at: ["bar", "line"],
    View: Network,
    shows: (p) => p.shape.network && roomBeside(p),
  },
  { id: "relay", group: "machine", at: ["bar", "line"], View: Relay },
  { id: "lamps-live", group: "live", at: ["line"], View: Lamps, shows: liveNow },
  { id: "light", group: "lamps", at: ["bar"], View: Light },
  { id: "keys", group: "lamps", at: ["bar"], View: Keys },
  { id: "vibra", group: "lamps", at: ["bar"], View: Vibra },
  { id: "sound", group: "lamps", at: ["bar", "line"], View: Sound, shows: (p) => p.shape.sound && roomBeside(p) },
  { id: "live", group: "live", at: ["bar"], View: Live, shows: liveNow },
  { id: "not-kept", group: "live", at: ["bar", "line"], View: NotKept, shows: unsavedNow },
  { id: "clock", group: "clock", at: ["bar", "line"], View: Time, shows: ({ shape }) => shape.clock },
];
