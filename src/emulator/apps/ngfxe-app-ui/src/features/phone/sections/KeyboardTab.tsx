// SPDX-License-Identifier: MPL-2.0
// The menu's Keyboard section (the key map's only place while a phone runs): the phone's keys and the window's
// shortcuts in one grid (`../menu/KeymapSummary.tsx`), the map's editor and reload in the phone keys' head.

import { PencilIcon, RefreshCwIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { phoneHasCtrl } from "../../../model/input/shortcuts";
import { firstInReach } from "../../../model/skin/keycaps";
import { useApp, useAppStore } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { KeymapSummary } from "../menu/KeymapSummary";
import { usePhoneUi } from "../PhoneUi";

/** The key map and the window's shortcuts: *Edit…* opens the map's text, *Reload* reads it again. */
export function KeyboardTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const keymap = useApp((s) => s.keymap);
  const shortcuts = useApp((s) => s.shortcuts);
  const phoneCtrl = useApp(phoneHasCtrl);
  return (
    <KeymapSummary
      face={phone.face}
      keymap={keymap}
      keysDown={phone.status.keys_down}
      held={ui.held}
      shortcuts={shortcuts}
      phoneCtrl={phoneCtrl}
      reached={firstInReach(phone.face, phone.status.pose)}
      actions={
        <>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              store.getState().openDialog("editor");
            }}
          >
            <PencilIcon /> Edit…
          </Button>
          <Button
            variant="ghost"
            size="sm"
            pull="end"
            onClick={() => {
              store.getState().runCommand("keymap-reload");
            }}
          >
            <RefreshCwIcon /> Reload
          </Button>
        </>
      }
    />
  );
}
