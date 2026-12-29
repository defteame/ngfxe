// SPDX-License-Identifier: MPL-2.0
// The device's screen in the Android app: it stays on while a phone runs and is not paused, as nobody touches a phone
// that rings or shows a game's demo. The page says when; the shell keeps the screen on, and lets go of it once nobody
// has touched the device for ten minutes.

import { useEffect } from "react";

import { tellShell } from "@ngfxe/host-web/transport";

import { useApp } from "../store/context";

/** Tells the Android app's shell whether a phone runs (module head); elsewhere there is nobody to tell. */
export function useScreenOn(): void {
  const runs = useApp((s) => s.phone !== null && !s.phone.status.paused);
  useEffect(() => {
    tellShell(runs ? "!screen on" : "!screen off");
  }, [runs]);
}
