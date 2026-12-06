// SPDX-License-Identifier: MPL-2.0
// A colour mode's sign: the moon for dark, the sun for light, a screen for the system's.

import { MonitorIcon, MoonIcon, SunIcon } from "lucide-react";

import type { Mode } from "./theme";

export function ModeIcon({ mode }: { mode: Mode }) {
  const Icon = mode === "dark" ? MoonIcon : mode === "light" ? SunIcon : MonitorIcon;
  return <Icon aria-hidden="true" />;
}
