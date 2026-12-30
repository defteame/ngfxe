// SPDX-License-Identifier: MPL-2.0
// Privacy where it is asked for (the running phone's top bar, the desktop app's Home, a model's page, a phone sheet's
// ⋯, the palette): the notice's words for this host and nothing more (`privacyNotice`), in the kit's info dialog (the
// focus kept inside and given back; Escape and × close it, and on a phone's window a Close at its foot too). A chunk of
// its own (`../../app/App.tsx` loads it on first open).

import {
  Dialog,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { diagNote } from "../../core/env";
import { pageEnv } from "../../core/flags";
import { PRIVACY_TITLE, privacyNotice } from "../../model/privacy/notice";
import { countsOffered, privacyPlace } from "../../model/privacy/place";
import { useApp, useAppStore } from "../../store/context";

export function PrivacyNote() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "privacy");
  const close = () => {
    store.getState().closeDialog();
  };
  const place = privacyPlace();
  // the counts named where the page can send them, the Settings menu's own test
  const notice = privacyNotice(place, countsOffered());
  // a development build's diagnostics, where its environment names them (never prod's)
  const diag = diagNote(pageEnv());
  const giveBack = useOpenerFocus(open);
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        if (!o) close();
      }}
    >
      <DialogContent
        layout="sections"
        data-privacy-dialog={place}
        onCloseAutoFocus={(e) => {
          giveBack(e);
          if (e.defaultPrevented || store.getState().phone === null) return;
          // opened where nothing stays to take the keyboard back (the palette): the running phone
          e.preventDefault();
          document.querySelector<HTMLElement>("[data-phone-keys]")?.focus({ preventScroll: true });
        }}
      >
        <DialogHeader>
          <DialogTitle>{PRIVACY_TITLE}</DialogTitle>
          <DialogDescription>
            <span className="text-foreground">{notice.lead}</span> {notice.rest}
          </DialogDescription>
          {diag ? (
            <p className="text-muted-foreground" data-privacy-diag="">
              {diag}
            </p>
          ) : null}
        </DialogHeader>
        <DialogCloseFooter />
      </DialogContent>
    </Dialog>
  );
}
