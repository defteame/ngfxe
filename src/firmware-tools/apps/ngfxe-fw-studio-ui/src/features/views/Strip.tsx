// SPDX-License-Identifier: MPL-2.0
// A die's regions as a strip, each in its kind's colour, the one selected marked.

import type { DieReport } from "@ngfxe/fw-studio-client";

import { cn } from "@ngfxe/ui-kit/utils";
import { hex8, sizeText } from "../../model/format";
import { regionColor } from "./tones";

/** The strip: the die's regions in proportion, each at least 2 px, a click choosing one. */
export function Strip({
  die,
  selected,
  onPick,
}: {
  die: DieReport;
  selected: number | null;
  onPick: (i: number) => void;
}) {
  const total = Math.max(1, die.size);
  return (
    <div role="group" aria-label="The die's map" className="relative h-6.5 w-full overflow-hidden rounded-sm bg-muted">
      {die.regions.map((r, i) => {
        const len = r.range.end - r.range.start;
        const label = `${r.label}: ${hex8(r.address)} .. ${hex8(r.address + len)}, ${sizeText(len)}`;
        return (
          <button
            key={i}
            type="button"
            aria-label={label}
            title={label}
            className={cn(
              "absolute top-0 bottom-0",
              selected === i && "z-(--z-raised) ring-2 ring-foreground ring-inset",
            )}
            style={{
              left: `${(r.range.start / total) * 100}%`,
              width: `max(2px, ${(len / total) * 100}%)`,
              background: regionColor(r.kind),
            }}
            onClick={() => {
              onPick(i);
            }}
          />
        );
      })}
    </div>
  );
}
