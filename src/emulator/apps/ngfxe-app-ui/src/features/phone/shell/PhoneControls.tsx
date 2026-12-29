// SPDX-License-Identifier: MPL-2.0
// The phone's controls on a phone's window (`docs/architecture/ui.md`, the shells), each an icon and a word: on a phone
// that opens, Open or Close (`./PoseSwitch.tsx`); View (its sheet, `./ViewSheet.tsx`) and Menu (the menu's sheet, with
// the count of notices the immersive view held), and beside them the bar's toggle (`./BarToggle.tsx`). Two shapes: in the phone's bar beside its meters (`bar`: the bar's quiet
// buttons, the toggle the bar's own), and on a sideways window, whose height the phone takes, a cluster in the stage's
// bottom right corner under the phone's status, the toggle a cluster of its own (`cluster`), the controls fading while
// hidden.

import { EyeIcon, MenuIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Stow } from "@ngfxe/ui-kit/components/motion";
import { useHeldNotices } from "@ngfxe/ui-kit/components/sonner";
import { opensWide } from "../../../model/skin/closeUp";
import { nextMove } from "../../../model/skin/views";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { BarToggle, useBarStowed } from "./BarToggle";
import { HeldBadge } from "./HeldBadge";
import { usePhoneUi } from "../PhoneUi";
import { PoseSwitch } from "./PoseSwitch";
import { ViewSheet } from "./ViewSheet";

export function PhoneControls({ shape = "cluster" }: { shape?: "bar" | "cluster" }) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const stowed = useBarStowed();
  const [view, setView] = useState(false);
  // beside Open or Close the narrowest windows have room for the words alone
  const { lineMore } = useShellLayout();
  const opens = useApp((s) => s.phone !== null && nextMove(s.phone) !== null);
  const icons = !opens || lineMore.icons;
  const { unseen } = useHeldNotices();
  // one name with the control that stands beside such a phone held sideways (`../closeup/ToolButton.tsx`)
  const word = useApp((s) => s.phone !== null && opensWide(s.phone.face)) ? "App" : "Menu";
  const menu = unseen > 0 ? `${word} (${String(unseen)} new ${unseen === 1 ? "notice" : "notices"})` : word;
  const openView = () => {
    setView(true);
  };
  const openMenu = () => {
    store.getState().setMenu(true);
  };
  const sheet = <ViewSheet open={view} onOpenChange={setView} focusStage={ui.focusStage} />;
  const badge = unseen > 0 ? <HeldBadge n={unseen} className="-top-1 -right-1" /> : null;
  if (shape === "bar") {
    return (
      <div
        role="group"
        aria-label="The phone's controls"
        className="flex shrink-0 items-center gap-0.5 text-foreground"
        data-phone-controls="bar"
      >
        <PoseSwitch icon={icons} />
        <Button
          variant="ghost"
          size="bar"
          data-stage-view=""
          aria-haspopup="dialog"
          aria-expanded={view}
          onClick={openView}
        >
          {icons ? <EyeIcon aria-hidden="true" /> : null}
          View
        </Button>
        <Button variant="ghost" size="bar" aria-label={menu} data-menu-toggle="controls" onClick={openMenu}>
          {icons ? <MenuIcon aria-hidden="true" /> : null}
          {word}
          {badge}
        </Button>
        {sheet}
      </div>
    );
  }
  return (
    <div className="flex items-end gap-1.5">
      <Stow shown={!stowed} away="fade" edge="right">
        <ControlCluster
          size="bar"
          aria-label="The phone's controls"
          className="pointer-events-auto"
          data-phone-controls=""
        >
          <PoseSwitch shape="cluster" />
          <ClusterButton data-stage-view="" aria-haspopup="dialog" aria-expanded={view} onClick={openView}>
            <EyeIcon aria-hidden="true" />
            View
          </ClusterButton>
          <ClusterButton aria-label={menu} data-menu-toggle="controls" onClick={openMenu}>
            <MenuIcon aria-hidden="true" />
            {word}
            {badge}
          </ClusterButton>
        </ControlCluster>
      </Stow>
      <BarToggle shape="cluster" />
      {sheet}
    </div>
  );
}
