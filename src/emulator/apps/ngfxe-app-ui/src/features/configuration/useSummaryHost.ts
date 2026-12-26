// SPDX-License-Identifier: MPL-2.0
// What the options' short words depend on beyond the options (`SummaryHost`): the host's internet and relay for a new
// phone (the relay for one with Java apps), the face's push to talk, cover, Pop-Port line, camera, infrared, battery,
// display, buzzer, Bluetooth and sensors, and whether this is the desktop app's window.

import { useMemo } from "react";

import { inDesktop } from "../../core/env";
import type { Face } from "../../core/types";
import { hasPtt } from "../../model/options/internet";
import type { SummaryHost } from "../../model/options/summary";
import { glassOf } from "../../model/skin/layout";
import { useApp } from "../../store/context";
import { summaryHost } from "../../store/phones";

/** The summaries' host for `face` (null: not known yet). */
export function useSummaryHost(face: Face | null): SummaryHost {
  // a phone without packet data has no internet, whatever the host has
  const host = useApp((s) => summaryHost(s).internet);
  const internet = face?.abilities.packet_data === false ? null : host;
  const relay = useApp((s) => summaryHost(s).relay) && face?.abilities.java !== false;
  const ptt = face !== null && hasPtt(face.names);
  const cover = face?.connectors.some((c) => c.kind === "functional-cover") === true;
  const popPort = face?.connectors.some((c) => c.options.some((a) => a.identified)) === true;
  const camera = face?.abilities.camera !== false;
  const infrared = face?.abilities.infrared !== false;
  const batteryCharge = face?.abilities.battery_charge !== false;
  const glass = face !== null && glassOf(face) !== null;
  const buzzer = face?.buzzer === true;
  const bluetooth = face?.bluetooth === true;
  const sensors = face?.sensors;
  return useMemo(
    () => ({
      internet,
      relay,
      ptt,
      cover,
      popPort,
      camera,
      infrared,
      batteryCharge,
      glass,
      buzzer,
      bluetooth,
      desktop: inDesktop(),
      ...(sensors?.length ? { sensors } : {}),
    }),
    [internet, relay, ptt, cover, popPort, camera, infrared, batteryCharge, glass, buzzer, bluetooth, sensors],
  );
}
