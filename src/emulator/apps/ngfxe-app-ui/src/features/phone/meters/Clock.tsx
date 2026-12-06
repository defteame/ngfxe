// SPDX-License-Identifier: MPL-2.0
// The machine's time and steps in the status bar, as tabular meter figures with the clock icon; the steps short, their
// whole figure in the tooltip and in Status.

import { ClockIcon } from "lucide-react";
import { memo } from "react";

import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { stepsShort } from "../../../model/status/meterWords";
import { clockText, stepsText } from "../../../model/status/status";

/** The machine's time and, where the bar has room (`steps`), its steps. */
export const Clock = memo(function Clock({ ms, count, steps }: { ms: number; count: number; steps: boolean }) {
  return (
    <span className="inline-flex shrink-0 items-center gap-2.5 px-1.5 font-medium tabular-nums" data-clock="">
      <Tip side="top" tip="Machine time">
        <span className="inline-flex items-center gap-1.5 text-foreground" data-clock-time="">
          <ClockIcon className="size-icon-xs shrink-0 text-muted-foreground" aria-hidden="true" />
          {clockText(ms)}
        </span>
      </Tip>
      {steps ? (
        <Tip side="top" tip={`${stepsText(count)} steps`}>
          <span data-steps="">{stepsShort(count)}</span>
        </Tip>
      ) : null}
    </span>
  );
});
