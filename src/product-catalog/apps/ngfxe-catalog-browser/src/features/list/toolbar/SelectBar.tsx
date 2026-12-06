// SPDX-License-Identifier: MPL-2.0
// Select: while it is on (Escape ends it), a click ticks a card or a row for the comparison instead of opening it. Its
// count, Compare and *Remove all* stand beside it.

import { ListChecksIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";

import { COMPARE_MAX } from "../../../model/compare.ts";
import { href } from "../../../model/routes.ts";
import type { CompareSet } from "../../../store/prefs.ts";
import { navigate } from "../../../shared/lib/router.ts";

export function SelectBar({
  on,
  onChange,
  compare,
}: {
  on: boolean;
  onChange: (on: boolean) => void;
  compare: CompareSet;
}): ReactNode {
  const n = compare.ids.length;
  return (
    <div className="flex flex-wrap items-center gap-2" data-testid="select-bar">
      <Button variant="outline" aria-pressed={on} onClick={() => onChange(!on)}>
        <ListChecksIcon aria-hidden="true" /> Select
      </Button>
      {on ? (
        <>
          <span className="text-note text-muted-foreground tabular-nums" data-testid="selected" aria-live="polite">
            {n} selected, up to {COMPARE_MAX}
          </span>
          {/* the two wrap together: the ghost never starts a row on its own */}
          <span className="flex items-center gap-2">
            <Button disabled={n < 2} onClick={() => navigate(href.compare(compare.ids))} data-testid="select-compare">
              Compare
            </Button>
            <Button variant="ghost" disabled={n === 0} onClick={compare.clear}>
              Remove all
            </Button>
          </span>
        </>
      ) : null}
    </div>
  );
}
