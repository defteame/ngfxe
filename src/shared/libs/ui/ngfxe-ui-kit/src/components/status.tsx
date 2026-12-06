// SPDX-License-Identifier: MPL-2.0
// A state's marks on every page: a dot (`StatusDot`) beside a state's word (a panel's head, the status bar, a sheet's
// head), and a badge (`StatusBadge`) where the state is the word itself (beside a phone's name). Four tones, each the
// theme's `--status-*`: running (`live`), a warning (`warn`), nothing to report (`quiet`), failed (`error`). A hollow
// dot is its tone's 1.5 px ring; a quiet one at the faint level (3:1).

import type { ComponentProps } from "react";

import { cn } from "../utils";
import { Badge } from "./badge";

/** A state's tone. */
export type StatusTone = "live" | "warn" | "quiet" | "error";

const DOT: Record<StatusTone, string> = {
  live: "bg-status-live",
  warn: "bg-status-warn",
  quiet: "bg-status-quiet",
  error: "bg-status-error",
};

/** A hollow dot's ring in each tone. */
const RING: Record<StatusTone, string> = {
  live: "shadow-[inset_0_0_0_1.5px_var(--status-live)]",
  warn: "shadow-[inset_0_0_0_1.5px_var(--status-warn)]",
  quiet: "shadow-[inset_0_0_0_1.5px_var(--status-quiet)]",
  error: "shadow-[inset_0_0_0_1.5px_var(--status-error)]",
};

/** The badge's tint for each tone (a quiet one the muted fill). */
const BADGE = { live: "success", warn: "warning", quiet: "outline", error: "destructive" } as const;

/** A state's dot (decorative: its word is beside it); `hollow`, its ring alone. */
function StatusDot({
  tone,
  hollow = false,
  className,
  ...props
}: ComponentProps<"span"> & { tone: StatusTone; hollow?: boolean }) {
  return (
    <span
      aria-hidden="true"
      data-slot="status-dot"
      data-tone={tone}
      data-hollow={hollow ? "" : undefined}
      className={cn("size-1.5 shrink-0 rounded-full", hollow ? RING[tone] : DOT[tone], className)}
      {...props}
    />
  );
}

/** A state as a badge, in its tone, at a row's size. */
function StatusBadge({ tone, ...props }: Omit<ComponentProps<typeof Badge>, "variant"> & { tone: StatusTone }) {
  return <Badge variant={BADGE[tone]} size="note" data-tone={tone} {...props} />;
}

export { StatusBadge, StatusDot };
