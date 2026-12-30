// SPDX-License-Identifier: MPL-2.0
// What is live or wrong on a phone's bar (`../registry/meters.tsx`'s `line`): this device's camera and microphone while
// the phone uses them, in the live tone; those it wants and has not got (`../panels/useAsks.ts`) and a gateway that fails
// (`./RelayMeter.tsx`), each by its sign. Each is there only while it is so, all of them in one item, across the bar
// (`../shell/PhoneBar.module.css`), so they take no more of its length than one sign: between the network and the speed,
// or in the network's place where there is no room for both (`../../../shared/layout/line.ts`).
//
// A press says again what the phone wants, one after the other, where that has folded into its sign; else it opens
// Configuration for the camera and the microphone, Status for the gateway. The desktop's bar has an item for each, and
// LIVE (`./LivePill.tsx`); with the bar hidden its arrow says what is live (`../shell/BarCorner.tsx`).

import { CameraIcon, CameraOffIcon, MicIcon, MicOffIcon } from "lucide-react";
import { memo } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { liveWhat } from "../../../model/status/meterWords";
import { relayItem } from "../../../model/status/relayWords";
import { useApp } from "../../../store/context";
import type { AskSigns } from "../panels/useAsks";
import { MeterItem, TONE } from "./MeterItem";
import { RELAY_SIGNS, RELAY_TONES } from "./relaySigns";

/** The signs' size by how many there are: together they are no longer across the bar than a finger's target. */
const SIZE = ["", "", "size-3.5", "size-3"] as const;

/** `camera`, `mic`: the phone has this device's; `asks`: it wants them; `relay`: it uses a gateway that fails. */
export const PlaceSigns = memo(function PlaceSigns({
  camera,
  mic,
  asks,
  relay,
}: {
  camera: boolean;
  mic: boolean;
  asks: AskSigns;
  relay: boolean;
}) {
  const health = useApp((s) => (relay ? (s.gateway?.health ?? null) : null));
  const gateway = health === null ? null : relayItem(health);
  const live = liveWhat(camera, mic);
  const signs = [
    camera ? { Sign: CameraIcon, tone: "text-live", lamp: "camera" } : null,
    mic ? { Sign: MicIcon, tone: "text-live", lamp: "mic" } : null,
    asks.camera === null ? null : { Sign: CameraOffIcon, tone: TONE.warn },
    asks.mic === null ? null : { Sign: MicOffIcon, tone: TONE.warn },
    gateway === null ? null : { Sign: RELAY_SIGNS[gateway.tone], tone: RELAY_TONES[gateway.tone] },
  ].filter((s) => s !== null);
  if (signs.length === 0) return null;
  const said = [
    live === null ? null : `${live.charAt(0).toUpperCase()}${live.slice(1)} in use`,
    asks.camera?.title,
    asks.mic?.title,
    gateway?.said,
  ].filter((w) => w != null);
  const again = (["camera", "mic"] as const).filter((kind) => asks[kind]?.folded === true);
  const ofDevice = live !== null || asks.camera !== null || asks.mic !== null;
  return (
    <MeterItem
      said={said.join(". ")}
      opens={ofDevice ? "config" : "status"}
      again={again}
      {...(live === null ? {} : { "data-live-lamps": "" })}
      {...(asks.camera === null ? {} : { "data-camera-wanted": "" })}
      {...(asks.mic === null ? {} : { "data-mic-wanted": "" })}
      {...(health === null || gateway === null ? {} : { "data-relay": health.state })}
    >
      <span className="flex items-center gap-0.5" data-place-signs="">
        {signs.map(({ Sign, tone, lamp }, i) => (
          <Sign
            key={i}
            aria-hidden="true"
            className={cn(SIZE[Math.min(signs.length, 3)], tone)}
            {...(lamp === undefined ? {} : { "data-live-lamp": lamp })}
          />
        ))}
      </span>
    </MeterItem>
  );
});
