// SPDX-License-Identifier: MPL-2.0
// A live level (a microphone's input): a short bar on a faint track, filled in the live status colour; a `meter` to
// assistive technology.

import type { ComponentProps } from "react";

import { cn } from "../utils";

function Level({
  value,
  max = 1,
  label,
  valueText,
  className,
  ...props
}: Omit<ComponentProps<"span">, "children" | "role"> & {
  /** The level, from 0 to `max`. */
  value: number;
  max?: number;
  /** Its name (`aria-label`), where no label names it. */
  label?: string | undefined;
  /** The level as words (`aria-valuetext`). */
  valueText?: string | undefined;
}) {
  const share = max > 0 ? Math.min(1, Math.max(0, value / max)) : 0;
  return (
    <span
      role="meter"
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={Math.min(max, Math.max(0, value))}
      aria-valuetext={valueText}
      aria-label={label}
      data-slot="level"
      className={cn("relative inline-block h-1.5 w-16 shrink-0 overflow-hidden rounded-full bg-tint", className)}
      {...props}
    >
      <span
        aria-hidden="true"
        className="absolute inset-0 origin-left rounded-full bg-status-live"
        style={{ transform: `scaleX(${String(share)})` }}
      />
    </span>
  );
}

export { Level };
