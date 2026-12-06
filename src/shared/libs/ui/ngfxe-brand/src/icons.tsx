// SPDX-License-Identifier: MPL-2.0
// The density icons (auto, compact, comfortable).

import { MonitorSmartphoneIcon, Rows3Icon, Rows4Icon } from "lucide-react";

import type { DensityChoice } from "@ngfxe/ui-kit/theme";

export function DensityIcon({ density }: { density: DensityChoice }) {
  const Icon = density === "auto" ? MonitorSmartphoneIcon : density === "compact" ? Rows4Icon : Rows3Icon;
  return <Icon aria-hidden="true" />;
}
