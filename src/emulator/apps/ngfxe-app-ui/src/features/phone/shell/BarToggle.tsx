// SPDX-License-Identifier: MPL-2.0
// The phone's bar toggle on a phone's window (`docs/architecture/ui.md`, the shells): one control that hides the bar
// and brings it back, in the same place and size either way, its chevron alone turning (the kit's `Turn`). Hidden is
// the person's choice, kept in this browser (`barCollapsed`); the immersive view hides the bars its own way
// (`useBarStowed`). Two shapes: at the bar's end the bar's own tab (`bar`: a bar control's quiet fill while the bar
// shows, the tab's whole shape while hidden, never a button inside a tab), and on a sideways window a cluster beside
// the controls (`cluster`).

import { ChevronDownIcon } from "lucide-react";

import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Turn } from "@ngfxe/ui-kit/components/motion";
import { cn } from "@ngfxe/ui-kit/utils";
import { barsOf } from "../../../shared/layout/shell";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { useImmersive } from "../immersive";

/** The toggle's words by shape and state. */
export const BAR_WORDS = {
  bar: { hide: "Hide bar", show: "Show bar" },
  cluster: { hide: "Hide controls", show: "Show controls" },
} as const;

/** Whether the phone's bar is hidden now: the person's choice, on a phone's window, outside the immersive view
 *  (`barsOf`, the one rule for every bar). */
export function useBarStowed(): boolean {
  const collapsed = useApp((s) => s.barCollapsed);
  const immersive = useImmersive();
  return barsOf(useShellLayout().shell, { immersive, peek: false, collapsed }).stowed;
}

export function BarToggle({ shape }: { shape: "bar" | "cluster" }) {
  const store = useAppStore();
  const stowed = useBarStowed();
  const words = BAR_WORDS[shape][stowed ? "show" : "hide"];
  const toggle = () => {
    store.getState().setBarCollapsed(!stowed);
  };
  const icon = (
    <Turn turned={stowed}>
      <ChevronDownIcon />
    </Turn>
  );
  if (shape === "bar") {
    return (
      <button
        type="button"
        className="group relative flex size-full flex-col items-center outline-none select-none [&_svg]:pointer-events-none [&_svg]:size-icon-xs [&_svg]:shrink-0"
        aria-label={words}
        aria-expanded={!stowed}
        data-bar-toggle=""
        onClick={toggle}
      >
        {/* its quiet fill and focus ring: a bar control's while the bar shows, the tab's own shape while hidden */}
        <span
          aria-hidden="true"
          className={cn(
            "pointer-events-none absolute transition-colors duration-(--dur-fast) group-hover:bg-hover group-focus-visible:outline-(length:--focus-width) group-focus-visible:outline-offset-(--focus-offset-inset) group-focus-visible:outline-ring group-focus-visible:outline-solid group-active:bg-pressed",
            stowed
              ? "inset-0 rounded-tl-sm"
              : "inset-x-0 top-[calc((var(--spacing-control)-var(--spacing-control-sm)+0.25rem)/2)] h-[calc(var(--spacing-control-sm)-0.25rem)] rounded-md",
          )}
          data-bar-toggle-fill=""
        />
        <span className="relative flex h-control w-full items-center justify-center">{icon}</span>
      </button>
    );
  }
  return (
    <ControlCluster size="bar" aria-label={words} className="pointer-events-auto" data-bar-toggle-cluster="">
      <ClusterButton aria-label={words} aria-expanded={!stowed} data-bar-toggle="" onClick={toggle}>
        {icon}
      </ClusterButton>
    </ControlCluster>
  );
}
