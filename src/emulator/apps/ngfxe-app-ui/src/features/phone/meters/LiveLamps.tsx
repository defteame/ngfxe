// SPDX-License-Identifier: MPL-2.0
// This device's camera and microphone while the phone uses them, on a phone's bar (`../registry/meters.tsx`'s `line`):
// a lamp each, lit in the live tone and there only while in use (*Camera in use*, *Microphone in use*), each opening
// Configuration. The desktop's bar shows LIVE instead (`./LivePill.tsx`), which lets them go; with the bar hidden its
// arrow says it (`../shell/BarCorner.tsx`).

import { CameraIcon, MicIcon } from "lucide-react";
import { memo } from "react";

import { MeterItem } from "./MeterItem";

/** The live lamps: `camera`, `mic`, the source's name while the phone has it, else null. */
export const LiveLamps = memo(function LiveLamps({ camera, mic }: { camera: string | null; mic: string | null }) {
  return (
    <>
      {camera === null ? null : (
        <MeterItem said="Camera in use" opens="config" data-live-lamp="camera">
          <CameraIcon aria-hidden="true" className="text-live" />
        </MeterItem>
      )}
      {mic === null ? null : (
        <MeterItem said="Microphone in use" opens="config" data-live-lamp="mic">
          <MicIcon aria-hidden="true" className="text-live" />
        </MeterItem>
      )}
    </>
  );
});
