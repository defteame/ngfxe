// SPDX-License-Identifier: MPL-2.0
// The phone's bar toggle on a phone's window (`docs/architecture/ui.md`, the shells): one control that hides the bar
// and brings it back, in the same corner either way (`./BarTab.tsx`), its chevron turning (the kit's `Turn`): it points
// the way the bar goes. Hidden is the person's choice, kept in this browser (`barCollapsed`). In full screen the bar is
// back for a while only: there the toggle sends it away again at once, and nothing of the choice changes.

import { ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Turn } from "@ngfxe/ui-kit/components/motion";
import { barsOf } from "../../../shared/layout/shell";
import { useRail } from "../../../shared/layout/rail";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { useImmersive } from "../immersive";
import { usePhoneUi } from "../PhoneUi";

/** The toggle's words by state. */
export const BAR_WORDS = { hide: "Hide bar", show: "Show bar" } as const;

/** Its sign points the way the bar goes: out of the glass at its foot. */
const AWAY = { foot: ChevronDownIcon, right: ChevronRightIcon, left: ChevronLeftIcon } as const;

/** Whether the phone's bar is hidden now: the person's choice, on a phone's window, outside the immersive view
 *  (`barsOf`, the one rule for every bar). */
export function useBarStowed(): boolean {
  const collapsed = useApp((s) => s.barCollapsed);
  const immersive = useImmersive();
  return barsOf(useShellLayout().shell, { immersive, peek: false, collapsed }).stowed;
}

export function BarToggle() {
  const store = useAppStore();
  const { hideBars } = usePhoneUi();
  const rail = useRail();
  const immersive = useImmersive();
  const stowed = useBarStowed();
  const words = BAR_WORDS[stowed ? "show" : "hide"];
  const Away = AWAY[rail ?? "foot"];
  const toggle = () => {
    if (immersive) hideBars();
    else store.getState().setBarCollapsed(!stowed);
  };
  return (
    <Button
      variant="ghost"
      size="icon-bar"
      aria-label={words}
      aria-expanded={!stowed}
      data-bar-toggle=""
      onClick={toggle}
    >
      <Turn turned={stowed}>
        <Away aria-hidden="true" />
      </Turn>
    </Button>
  );
}
