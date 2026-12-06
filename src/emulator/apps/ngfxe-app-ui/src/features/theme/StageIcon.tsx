// SPDX-License-Identifier: MPL-2.0
// The stage settings as the menus and palette name and show them: Minimal a plain frame, Screen light blending colours,
// Phone lights a bulb.

import { BlendIcon, LightbulbIcon, RectangleHorizontalIcon } from "lucide-react";

import type { Icon } from "@ngfxe/ui-kit/registry";
import { STAGES, type Stage } from "../../store/store";

export const STAGE_WORDS: Record<Stage, string> = {
  minimal: "Minimal",
  dynamic: "Screen light",
  lights: "Phone lights",
};

/** A stage's icon (Minimal's a plain frame, never a box that reads as a checkbox). */
export function StageIcon({ stage }: { stage: Stage }) {
  const Icon = stage === "dynamic" ? BlendIcon : stage === "lights" ? LightbulbIcon : RectangleHorizontalIcon;
  return <Icon aria-hidden="true" />;
}

/** A stage's icon as a command's (made once: an icon is a component, the same one at every render). */
function stageIcon(stage: Stage): Icon {
  const Of = () => <StageIcon stage={stage} />;
  Of.displayName = `StageIcon(${stage})`;
  return Of;
}

export const STAGE_ICONS = Object.fromEntries(STAGES.map((st) => [st, stageIcon(st)])) as Record<Stage, Icon>;
