// SPDX-License-Identifier: MPL-2.0
// The running phone's status meters, one registration each (`docs/architecture/ui.md#how-to-add`; the kit's registry
// slots): what draws it, the places it stands in (the desktop's status bar, `bar`; the phone's status line, `line`, its
// meters a finger's 44 px) and whether it shows now. `../meters/StatusItems.tsx` lays a place's meters out; a meter added
// here is in every place it names.

import { slotsIn, type Slot } from "@ngfxe/ui-kit/registry";
import type { DspMode } from "../../../core/types";
import type { SteadyStatus } from "../../../model/status/pulse";
import { liveNow } from "../../../model/status/status";
import { notKept } from "../../../model/status/storageWords";
import type { BarShape } from "../../../shared/layout/shell";
import { CameraWanted } from "../meters/CameraWanted";
import { DspMeter } from "../meters/DspMeter";
import { LivePill } from "../meters/LivePill";
import { MicWanted } from "../meters/MicWanted";
import { NetworkMeter } from "../meters/NetworkMeter";
import { NotKeptMark } from "../meters/NotKeptMark";
import { PlaceSigns } from "../meters/PlaceSigns";
import { RelayMeter } from "../meters/RelayMeter";
import { SpeedMeter } from "../meters/SpeedMeter";
import type { AskSigns } from "../panels/useAsks";

/** Where a meter stands: the desktop's status bar or the phone's status line. */
export type MeterPlace = "bar" | "line";

/** What a meter is drawn from: the phone's status, the DSP, the place's room, the place itself, what the phone
 *  wants of this device, whether the gateway fails it, and whether it has failed itself. What moves with every report
 *  (the speed) its meter asks the store for. */
export interface MeterProps {
  status: SteadyStatus;
  dsp: DspMode;
  shape: BarShape;
  place: MeterPlace;
  /** What the phone wants of this device's camera and microphone. */
  asks: AskSigns;
  /** The phone uses the site's gateway, and that fails (`../../../model/status/relayWords.ts`). */
  relay: boolean;
  /** The phone has failed: nothing of it runs. */
  failed: boolean;
}

/** The running phone isn't being saved now. */
const unsavedNow = ({ status }: Pick<MeterProps, "status">) => notKept(status) !== "";

/** A meter's registration: the kit's slot, and whether it shows now (none: always). */
export type Meter = Slot<MeterPlace, MeterProps> & { shows?: (p: MeterProps) => boolean };

function Dsp({ dsp, shape }: MeterProps) {
  return <DspMeter dsp={dsp} words={shape.words} />;
}
function Speed({ status, shape }: MeterProps) {
  return <SpeedMeter paused={status.paused} fast={status.fast} words={shape.words} gauge={shape.gauge} />;
}
function Network({ status, shape }: MeterProps) {
  return <NetworkMeter status={status} words={shape.cell} />;
}
function Relay({ status, shape }: MeterProps) {
  return <RelayMeter status={status} words={shape.relay} />;
}
function Live({ status, shape }: MeterProps) {
  return <LivePill camera={status.live_camera} mic={status.live_mic} words={shape.live} />;
}
function Signs({ status, asks, relay }: MeterProps) {
  return <PlaceSigns camera={status.live_camera !== null} mic={status.live_mic !== null} asks={asks} relay={relay} />;
}
function Camera({ asks }: MeterProps) {
  return asks.camera === null ? null : <CameraWanted ask={asks.camera} />;
}
function Mic({ asks }: MeterProps) {
  return asks.mic === null ? null : <MicWanted ask={asks.mic} />;
}
function NotKept({ status, shape }: MeterProps) {
  return <NotKeptMark status={status} words={shape.unsaved} />;
}

const isLive = ({ status }: MeterProps) => liveNow(status);
const relayFailing = ({ relay }: MeterProps) => relay;
const cameraWanted = ({ asks }: MeterProps) => asks.camera !== null;
const micWanted = ({ asks }: MeterProps) => asks.mic !== null;
/** Something is live or wrong: a phone's bar has a sign for it. */
const placed = (p: MeterProps) => [isLive, cameraWanted, micWanted, relayFailing].some((is) => is(p));

/** The meters, from the end of the group that stands still to the one beside the bar's free room. What changes its
 *  length is last, the speed, so its figure moves nothing; what comes and goes is before it and moves the speed alone.
 *  A failed phone has no speed: its last figure would look as if it ran on. The vibra and the sound are the menu's
 *  Status section's, as the lights are. */
export const METERS: readonly Meter[] = [
  { id: "network", at: ["bar", "line"], View: Network, shows: ({ shape }) => shape.network },
  { id: "dsp", at: ["bar"], View: Dsp },
  { id: "signs", at: ["line"], View: Signs, shows: placed },
  { id: "not-kept", at: ["bar", "line"], View: NotKept, shows: unsavedNow },
  { id: "relay", at: ["bar"], View: Relay, shows: relayFailing },
  { id: "mic-wanted", at: ["bar"], View: Mic, shows: micWanted },
  { id: "camera-wanted", at: ["bar"], View: Camera, shows: cameraWanted },
  { id: "live", at: ["bar"], View: Live, shows: isLive },
  { id: "speed", at: ["bar", "line"], View: Speed, shows: ({ shape, failed }) => shape.speed && !failed },
];

/** The meters that show now in the place `p` names, of `meters` (the registrations), as they follow each other along
 *  it: a computer's bar has its free room before them, a phone's after them. */
export function metersShown(p: MeterProps, meters: readonly Meter[] = METERS): Meter[] {
  const shown = slotsIn(p.place, meters).filter((m) => m.shows?.(p) ?? true);
  return p.place === "bar" ? shown.reverse() : shown;
}
