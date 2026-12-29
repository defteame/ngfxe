// SPDX-License-Identifier: MPL-2.0
// The quick guide: ngfxe in a minute, a part under each head (`../../model/guide/quickGuide.ts`), in the kit's info
// dialog (a sheet at the foot on a phone-shaped window; only its body scrolls). Opened from the bars' Guide, a running
// phone's Help menu and its sheet's ⋯, and the palette. The focus goes to its text's top as it opens, the text named as
// the guide (a screen reader says its title, then reads from the top; the arrow keys scroll it; no ring, as on a menu
// section's body), and back to whoever opened it as it closes (a menu's row: the menu's button), else to the running
// phone; Escape, × and, on a phone's window, Close at its foot close it. The phones it names are the factory's table's,
// read the first time it opens where Home has not read them. A chunk of its own (`../../app/App.tsx` loads it on first
// open).

import { useEffect, useId, useRef } from "react";

import {
  Dialog,
  DialogBody,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { paletteKeys } from "@ngfxe/ui-kit/components/palette-hint";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { host } from "../../core/env";
import { GUIDE_DESCRIPTION, GUIDE_TITLE, guideFacts, quickGuide, type Run } from "../../model/guide/quickGuide";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { buildsImages, hostCan } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";

/** A run of a paragraph: its words; a control's name in the text's colour, apart from the words around it; a link out,
 *  in a new tab. */
function RunOf({ r }: { r: Run }) {
  if (typeof r === "string") return r;
  if ("ui" in r) return <span className="text-foreground">{r.ui}</span>;
  return (
    <TextLink href={r.href} target="_blank" rel="noreferrer">
      {r.link}
    </TextLink>
  );
}

export function GuideDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "guide");
  const support = useApp((s) => s.support);
  const shortcuts = useApp((s) => s.shortcuts);
  const files = useApp((s) => hostCan(s, "phone_files"));
  const builds = useApp(buildsImages);
  const id = useId();
  const text = useRef<HTMLDivElement>(null);
  const giveBack = useOpenerFocus(open);
  // the phones it names: the factory's table, read where nothing has read it yet (a phone started first)
  useEffect(() => {
    if (open) void store.getState().loadSupport();
  }, [open, store]);
  // under a finger alone no key is named (`fingerOnly`)
  const { fingerOnly } = useShellLayout();
  const parts = quickGuide(guideFacts(support, shortcuts, host(), paletteKeys(), fingerOnly, files, builds));
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        if (!o) store.getState().closeDialog();
      }}
    >
      <DialogContent
        layout="sections"
        size="wide"
        data-guide-dialog=""
        onOpenAutoFocus={(e) => {
          // its text's top, so it reads from there (its first link stands at its foot)
          e.preventDefault();
          text.current?.focus({ preventScroll: true });
        }}
        onCloseAutoFocus={(e) => {
          giveBack(e);
          if (e.defaultPrevented || store.getState().phone === null) return;
          // opened where nothing stays to take the keyboard back (the palette): the running phone
          e.preventDefault();
          document.querySelector<HTMLElement>("[data-phone-keys]")?.focus({ preventScroll: true });
        }}
      >
        <DialogHeader>
          <DialogTitle>{GUIDE_TITLE}</DialogTitle>
          <DialogDescription>{GUIDE_DESCRIPTION}</DialogDescription>
        </DialogHeader>
        <DialogBody>
          <div
            ref={text}
            role="document"
            aria-label={GUIDE_TITLE}
            tabIndex={-1}
            className="flex flex-col gap-6 outline-none"
            data-guide-text=""
            // the text focused whole as it opens draws no ring, so the body's room for one scrolls nothing (its
            // links' focus still does)
            onFocus={(e) => {
              if (e.target === e.currentTarget) e.stopPropagation();
            }}
          >
            {parts.map((part) => (
              <section
                key={part.id}
                className="flex flex-col gap-1"
                aria-labelledby={`${id}-${part.id}`}
                data-guide-part={part.id}
              >
                <SectionHead titleId={`${id}-${part.id}`}>{part.title}</SectionHead>
                <div className="flex flex-col gap-2 text-body text-muted-foreground">
                  {part.paragraphs.map((para, k) => (
                    <p key={k}>
                      {para.map((r, i) => (
                        <RunOf key={i} r={r} />
                      ))}
                    </p>
                  ))}
                </div>
              </section>
            ))}
          </div>
        </DialogBody>
        <DialogCloseFooter />
      </DialogContent>
    </Dialog>
  );
}
