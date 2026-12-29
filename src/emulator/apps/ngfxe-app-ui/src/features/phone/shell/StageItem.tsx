// SPDX-License-Identifier: MPL-2.0
// One control of the stage in its place (`../registry/stage.tsx`), which stands out where a person is to find it.

import { useApp } from "../../../store/context";
import type { StageControl, StageProps } from "../registry/stage";

export function StageItem({ control, ...at }: { control: StageControl } & Omit<StageProps, "told">) {
  const told = useApp((s) => control.told?.(s) ?? false);
  return <control.View {...at} told={told} />;
}
