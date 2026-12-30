// SPDX-License-Identifier: MPL-2.0
// The failing gateway's sign and colour by its tone (`../../../model/status/relayWords.ts`): a wait (amber hourglass), no
// internet (a released cloud, muted), a stop (red alert).

import { CircleAlertIcon, CloudOffIcon, HourglassIcon } from "lucide-react";

import { TONE } from "./MeterItem";

export const RELAY_TONES = { warn: TONE.warn, dim: TONE.dim, error: "font-medium text-destructive" } as const;
export const RELAY_SIGNS = { warn: HourglassIcon, dim: CloudOffIcon, error: CircleAlertIcon } as const;
