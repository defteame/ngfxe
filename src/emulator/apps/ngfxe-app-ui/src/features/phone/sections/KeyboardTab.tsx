// SPDX-License-Identifier: MPL-2.0
// The menu's Keyboard section (the key map's only place while a phone runs): the phone's keys and the window's
// shortcuts in one grid (`../menu/KeymapSummary.tsx`), with the page's own keys and who takes keys before the phone (a
// browser, a Mac's program that arranges windows); the map's editor and reload in the phone keys' head. While it is
// open the phone carries the computer's names for its keys (`../names/KeyNames.tsx`).

import { PencilIcon, RefreshCwIcon } from "lucide-react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { useStore } from "zustand";
import { inDesktop } from "../../../core/env";
import { phoneHasCtrl, phoneHasLetters, takenBefore } from "../../../model/input/shortcuts";
import { firstInReach } from "../../../model/skin/keycaps";
import { MOVE_KEY, nextMove } from "../../../model/skin/views";
import { useApp, useAppStore } from "../../../store/context";
import { installStore } from "../../../store/install";
import { type PhoneSession } from "../../../store/store";
import { KeymapSummary, type OwnKey } from "../menu/KeymapSummary";
import { usePhoneUi } from "../PhoneUi";

/** The page's own keys for `phone` as it stands: its commands by name; off the phone and back, where Tab is a key of the
 *  phone's (`letters`: its keyboard is reached); its lid. */
function ownKeys(phone: PhoneSession, letters: boolean): OwnKey[] {
  const move = nextMove(phone);
  return [
    { what: "Commands", key: "Ctrl+K" },
    ...(letters ? [{ what: "Out of the phone and back", key: "F6" }] : []),
    ...(move === null ? [] : [{ what: move.title, key: MOVE_KEY }]),
  ];
}

/** The key map and the window's shortcuts: *Edit…* opens the map's text, *Reload* reads it again. */
export function KeyboardTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const keymap = useApp((s) => s.keymap);
  const shortcuts = useApp((s) => s.shortcuts);
  const phones = { ctrl: useApp(phoneHasCtrl), letters: useApp(phoneHasLetters) };
  const installed = useStore(installStore, (s) => s.installed);
  const inTab = !inDesktop() && !installed;
  return (
    <KeymapSummary
      face={phone.face}
      keymap={keymap}
      keysDown={phone.status.keys_down}
      held={ui.held}
      shortcuts={shortcuts}
      phones={phones}
      own={ownKeys(phone, phones.letters)}
      before={takenBefore(phone.face, phones, inTab)}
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
