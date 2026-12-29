// SPDX-License-Identifier: MPL-2.0
// App in the phone's bar (`./PhoneStatusLine.tsx`): the app's menu, a sheet, with the count of the notices that the full
// screen held.

import { MenuIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { useHeldNotices } from "@ngfxe/ui-kit/components/sonner";
import { APP_WORD } from "../../../shared/layout/line";
import { useAppStore } from "../../../store/context";
import { HeldBadge } from "./HeldBadge";

export function AppButton() {
  const store = useAppStore();
  const { unseen } = useHeldNotices();
  return (
    <Button
      variant="ghost"
      size="bar"
      aria-label={unseen > 0 ? `${APP_WORD} (${String(unseen)} new ${unseen === 1 ? "notice" : "notices"})` : APP_WORD}
      data-menu-toggle="controls"
      onClick={() => {
        store.getState().setMenu(true);
      }}
    >
      <MenuIcon aria-hidden="true" />
      {APP_WORD}
      {unseen > 0 ? <HeldBadge n={unseen} className="-top-1 -right-1" /> : null}
    </Button>
  );
}
