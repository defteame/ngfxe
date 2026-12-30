// SPDX-License-Identifier: MPL-2.0
// The running phone's status meters, one registration each (`docs/architecture/ui.md#how-to-add`; the kit's registry
// slots): what draws it, the places it stands in (the desktop's status bar, `bar`; the phone's status line, `line`, its
// meters a finger's 44 px), its group (a rule between groups) and whether it shows now. `../meters/StatusItems.tsx`
// lays a place's meters out; a meter added here is in every place it names.

import { slotsIn, type Slot } from "@ngfxe/ui-kit/registry";
import type { DspMode } from "../../../core/types";
import type { SteadyStatus } from "../../../model/status/pulse";
import type { SoundOut } from "../../../model/status/status";
import { notKept } from "../../../model/status/storageWords";
import type { BarShape } from "../../../shared/layout/shell";
import { useApp } from "../../../store/context";
import { CameraWanted } from "../meters/CameraWanted";
import { Clock } from "../meters/Clock";
import { DspMeter } from "../meters/DspMeter";
import { Indicators } from "../meters/Indicators";
import { LiveLamps } from "../meters/LiveLamps";
import { LivePill } from "../meters/LivePill";
import { NetworkMeter } from "../meters/NetworkMeter";
import { NotKeptMark } from "../meters/NotKeptMark";
import { RelayMeter } from "../meters/RelayMeter";
import { SpeedMeter } from "../meters/SpeedMeter";
import type { AskSigns } from "../panels/useAsks";

/** Where a meter stands: the desktop's status bar or the phone's status line. */
export type MeterPlace = "bar" | "line";

/** What a meter is drawn from: the phone's status, the DSP, the place's room, where the sound goes, the place itself,
 *  what the phone wants of this device, and whether the phone has failed. What moves with every report (the speed, the
 *  time, the steps) its meter asks the store for. */
export interface MeterProps {
  status: SteadyStatus;
  dsp: DspMode;
  shape: BarShape;
  sound: SoundOut;
  place: MeterPlace;
  /** What the phone wants of this device's camera and microphone. */
  asks: AskSigns;
  /** The phone has failed: nothing of it runs. */
  failed: boolean;
}

/** This device's camera or microphone is the phone's now. */
const liveNow = ({ status }: Pick<MeterProps, "status">) => status.live_camera !== null || status.live_mic !== null;

/** The running phone isn't being saved now. */
const unsavedNow = ({ status }: Pick<MeterProps, "status">) => notKept(status) !== "";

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
  return <SpeedMeter paused={status.paused} fast={status.fast} words={shape.words} gauge={shape.gauge} />;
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
function Sound({ status, shape, sound, asks }: MeterProps) {
  return <Indicators status={status} levels={shape.levels} out={sound} mic={asks.mic} only={LAMPS.sound} />;
}
function Live({ status, shape }: MeterProps) {
  return <LivePill camera={status.live_camera} mic={status.live_mic} words={shape.live} />;
}
function Lamps({ status }: MeterProps) {
  return <LiveLamps camera={status.live_camera} mic={status.live_mic} />;
}
function Camera({ asks }: MeterProps) {
  return asks.camera === null ? null : <CameraWanted ask={asks.camera} />;
}
function NotKept({ status, shape }: MeterProps) {
  return <NotKeptMark status={status} words={shape.unsaved} />;
}
function Time({ shape }: MeterProps) {
  const ms = useApp((s) => s.pulse.guest_ms);
  const count = useApp((s) => s.pulse.steps);
  return <Clock ms={ms} count={count} steps={shape.steps} />;
}

/** The meters, in order: on a phone's bar the speed, the network and the sound first, so none of them moves as what is
 *  live or wrong comes and goes after them. What of them a phone's bar has no room for beside what is live or wrong is the shape's
 *  (`../../../shared/layout/line.ts`). A failed phone has no speed: its last figure would look as if it ran on. */
export const METERS: readonly Meter[] = [
  { id: "dsp", group: "machine", at: ["bar"], View: Dsp },
  {
    id: "speed",
    group: "machine",
    at: ["bar", "line"],
    View: Speed,
    shows: ({ shape, failed }) => shape.speed && !failed,
  },
  {
    id: "network",
    group: "machine",
    at: ["bar", "line"],
    View: Network,
    shows: ({ shape }) => shape.network,
  },
  { id: "relay", group: "machine", at: ["bar"], View: Relay },
  { id: "light", group: "lamps", at: ["bar"], View: Light },
  { id: "keys", group: "lamps", at: ["bar"], View: Keys },
  { id: "vibra", group: "lamps", at: ["bar"], View: Vibra },
  { id: "sound", group: "lamps", at: ["bar", "line"], View: Sound, shows: ({ shape }) => shape.sound },
  { id: "live", group: "live", at: ["bar"], View: Live, shows: liveNow },
  { id: "relay-line", group: "live", at: ["line"], View: Relay },
  { id: "lamps-live", group: "live", at: ["line"], View: Lamps, shows: liveNow },
  { id: "camera-wanted", group: "live", at: ["bar", "line"], View: Camera, shows: ({ asks }) => asks.camera !== null },
  { id: "not-kept", group: "live", at: ["bar", "line"], View: NotKept, shows: unsavedNow },
  { id: "clock", group: "clock", at: ["bar", "line"], View: Time, shows: ({ shape }) => shape.clock },
];

/** The meters that show now in the place `p` names, in order, of `meters` (the registrations). */
export function metersShown(p: MeterProps, meters: readonly Meter[] = METERS): Meter[] {
  return slotsIn(p.place, meters).filter((m) => m.shows?.(p) ?? true);
}
