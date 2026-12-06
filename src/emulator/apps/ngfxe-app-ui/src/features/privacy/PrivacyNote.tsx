// SPDX-License-Identifier: MPL-2.0
// Privacy where it is asked for (the running phone's top bar, the desktop app's Home, a model's page, a phone sheet's
// ⋯, the palette): the notice's words for this host and nothing more (`privacyNotice`), in the kit's info dialog (the
// focus kept inside and given back; Escape and × close it, and on a phone's window a Close at its foot too). A chunk of
// its own (`../../app/App.tsx` loads it on first open).

import { useLayoutEffect, useRef } from "react";

import {
  Dialog,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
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
  // whoever opened it gets the keyboard back as it closes; else the running phone (a menu item, the palette)
  const opener = useRef<Element | null>(null);
  useLayoutEffect(() => {
    if (open) opener.current = document.activeElement;
  }, [open]);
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
          // Radix gives the keyboard back to a dialog's trigger alone, and this one has none
          e.preventDefault();
          const o = opener.current;
          const back =
            o instanceof HTMLElement && o !== document.body && o.isConnected
              ? o
              : document.querySelector<HTMLElement>("[data-phone-keys]");
          back?.focus({ preventScroll: true });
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
