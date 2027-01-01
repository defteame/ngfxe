// SPDX-License-Identifier: MPL-2.0
// The dialog as a page asks for one: open or not, its title and a line under it, its body, its buttons at the foot, in
// the kit's frame (`../components/dialog.tsx`: focus kept inside, Escape closes, the rest of the page inert; a sheet at
// the bottom on a phone-shaped window; only the body scrolls, or all of it in a low window). A dialog never holds what
// runs behind it. Options: its width (`size`); an action at the foot's start (`footerStart`); a top that stays where it
// opened while the body grows (`grows`); a choice it insists on (`blocking`: no close button, Escape or click outside);
// where the focus goes on close (`onCloseFocus`) and on open (`initialFocus`); the page left visible beside it
// (`beside`: nothing dimmed, the dialog at the window's left, for one whose work shows on the page). With no buttons it
// is an info dialog, closed by its × (on a phone, a full-width Close at its foot, beside an action of its own at the
// start). With no body it is its head and foot alone.

import { Children, type ComponentProps, type ReactNode } from "react";

import { Button } from "../components/button";
import {
  Dialog as DialogRoot,
  DialogBody,
  DialogClose,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../components/dialog";
import { useOpenerFocus } from "../opener-focus";

interface DialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  /** A line under the title (the dialog's accessible description); it may hold a link. */
  description?: ReactNode;
  children?: ReactNode;
  /** The buttons at the foot: the dismiss, then the primary. */
  footer?: ReactNode;
  /** An action at the foot's start (neither the dismiss nor the primary), or a disabled primary's reason. */
  footerStart?: ReactNode;
  /** Its width where it is no sheet. */
  size?: ComponentProps<typeof DialogContent>["size"];
  /** A reading's width (the log, the credits): `size="reading"`. */
  wide?: boolean;
  /** Its top kept where it opened while its body grows; `form`: a short form's, a phone's sheet no higher than it. */
  grows?: ComponentProps<typeof DialogContent>["grows"];
  /** No close button, no Escape, no click outside: a choice must be made. */
  blocking?: boolean;
  /** Where the focus goes when it closes, instead of the control that opened it (`../opener-focus.ts`). */
  onCloseFocus?: () => void;
  /** The control the focus starts on as it opens, instead of its first (where it is there). */
  initialFocus?: () => HTMLElement | null;
  /** The page seen beside it: nothing dimmed, the dialog at the window's left. */
  beside?: boolean;
}

export function Dialog(p: DialogProps) {
  const body = Children.toArray(p.children).length > 0;
  const giveBack = useOpenerFocus(p.open);
  return (
    <DialogRoot
      open={p.open}
      onOpenChange={(o) => {
        if (!o) p.onClose();
      }}
    >
      <DialogContent
        layout="sections"
        size={p.size ?? (p.wide === true ? "reading" : "default")}
        grows={p.grows ?? false}
        beside={p.beside === true}
        showCloseButton={p.blocking !== true}
        onEscapeKeyDown={(e) => {
          if (p.blocking === true) e.preventDefault();
        }}
        onPointerDownOutside={(e) => {
          if (p.blocking === true) e.preventDefault();
        }}
        onOpenAutoFocus={(e) => {
          const el = p.initialFocus?.();
          if (el) {
            e.preventDefault();
            el.focus();
          }
        }}
        onCloseAutoFocus={(e) => {
          if (p.onCloseFocus) {
            e.preventDefault();
            p.onCloseFocus();
          } else if (document.activeElement === null || document.activeElement === document.body) {
            // no one's yet: the page may have moved it on as the window closed
            giveBack(e);
          }
        }}
        {...(p.description === undefined ? { "aria-describedby": undefined } : {})}
      >
        <DialogHeader>
          <DialogTitle>{p.title}</DialogTitle>
          {p.description === undefined ? null : <DialogDescription>{p.description}</DialogDescription>}
        </DialogHeader>
        {body ? <DialogBody>{p.children}</DialogBody> : null}
        {p.footer !== undefined ? (
          <DialogFooter start={p.footerStart}>{p.footer}</DialogFooter>
        ) : p.footerStart !== undefined ? (
          // an info dialog with an action of its own (Clear): the action, and on a phone the full-width Close too
          <DialogFooter start={p.footerStart}>
            {p.blocking === true ? null : (
              <DialogClose asChild>
                <Button variant="outline" className="hidden phone:inline-flex">
                  Close
                </Button>
              </DialogClose>
            )}
          </DialogFooter>
        ) : p.blocking === true ? null : (
          <DialogCloseFooter />
        )}
      </DialogContent>
    </DialogRoot>
  );
}
