// SPDX-License-Identifier: MPL-2.0
// *Try other emulators*: other people's emulators (`@ngfxe/brand/project`'s `OTHER_EMULATORS`), in the kit's small info
// dialog, its title and its line over a card for each. A card: its name, and whose it is at its right (under the name
// where the row has no room); what it runs; then its site, the card's main button, and its source, a quiet one, each
// with the arrow of an outside page; where the two cannot share a line (a phone's width, a touch layout) the source
// stands under the site, drawn back by its padding so its words line up with the card's. Each opens in a new tab, from
// the desktop app in the system's browser (its window hands every new window to it), and is named whole for a screen
// reader (`../../model/emulators/words.ts`). The focus goes in as it opens: opened by the keyboard, onto its × (the
// kit's dialog passes over links, and the card's buttons are links: the first Tab reaches the site); by a pointer, onto
// the dialog itself. It goes back to whoever opened it as it closes (a menu's row: the menu's button), else to the
// running phone; Escape, × and, on a phone's window, Close at its foot close it. Opened from the top bars' button, the
// Settings menu's item where a bar has no room, a running phone's Help menu and the palette.

import { ArrowUpRightIcon } from "lucide-react";
import { useId } from "react";

import { OTHER_EMULATORS, type OtherEmulator } from "@ngfxe/brand/project";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Card } from "@ngfxe/ui-kit/components/card";
import {
  Dialog,
  DialogCloseFooter,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@ngfxe/ui-kit/components/dialog";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { inDesktop } from "../../core/env";
import {
  byLine,
  EMULATORS_DESCRIPTION,
  EMULATORS_TITLE,
  siteName,
  siteWords,
  sourceName,
  sourceWords,
} from "../../model/emulators/words";
import { useApp, useAppStore } from "../../store/context";

/** One emulator's card. */
function EmulatorCard({ e, desktop }: { e: OtherEmulator; desktop: boolean }) {
  const id = useId();
  return (
    <li>
      <Card role="article" aria-labelledby={id} data-other-emulator={e.name}>
        <div className="flex flex-col gap-1 p-4">
          {/* the name, and whose it is at the row's end; under the name, whole, where the row has no room */}
          <div className="flex flex-wrap items-baseline justify-between gap-x-3">
            <h3 id={id} className="text-body font-strong text-foreground">
              {e.name}
            </h3>
            <p className="text-note whitespace-nowrap text-muted-foreground">{byLine(e)}</p>
          </div>
          <p className="text-body text-pretty text-muted-foreground">{e.runs}</p>
          {/* its site, the main way in, and its source; where they cannot share a line the source stands under the
              site, 8 px below it, its words drawn back to the card's text (its pull) and its foot by its own room
              under its words, so they stand as far above the card's edge as the name stands below it */}
          <div className="mt-3 flex flex-wrap items-start gap-x-5 gap-y-2">
            <Button asChild variant="outline" size="sm">
              <a
                href={e.site}
                target="_blank"
                rel="noreferrer"
                aria-label={siteName(e, desktop)}
                data-emulator-link="site"
              >
                {siteWords(e)}
                <ArrowUpRightIcon aria-hidden="true" />
              </a>
            </Button>
            <Button
              asChild
              variant="ghost"
              size="sm"
              pull="start"
              className="-mb-[calc((var(--spacing-control-sm)-var(--text-body--line-height))/2)]"
            >
              <a
                href={e.source}
                target="_blank"
                rel="noreferrer"
                aria-label={sourceName(e, desktop)}
                data-emulator-link="source"
              >
                {sourceWords(e)}
                <ArrowUpRightIcon aria-hidden="true" />
              </a>
            </Button>
          </div>
        </div>
      </Card>
    </li>
  );
}

export function OtherEmulatorsDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.dialog === "emulators");
  const giveBack = useOpenerFocus(open);
  const desktop = inDesktop();
  return (
    <Dialog
      open={open}
      onOpenChange={(o) => {
        if (!o) store.getState().closeDialog();
      }}
    >
      <DialogContent
        size="small"
        data-emulators-dialog=""
        onCloseAutoFocus={(e) => {
          giveBack(e);
          if (e.defaultPrevented || store.getState().phone === null) return;
          // opened where nothing stays to take the keyboard back (the palette): the running phone
          e.preventDefault();
          document.querySelector<HTMLElement>("[data-phone-keys]")?.focus({ preventScroll: true });
        }}
      >
        <DialogHeader>
          <DialogTitle>{EMULATORS_TITLE}</DialogTitle>
          <DialogDescription>{EMULATORS_DESCRIPTION}</DialogDescription>
        </DialogHeader>
        {/* a card each, a step apart; a long list scrolls here, the frame never does */}
        <ul className="flex min-h-0 flex-col gap-3 overflow-y-auto">
          {OTHER_EMULATORS.map((e) => (
            <EmulatorCard key={e.name} e={e} desktop={desktop} />
          ))}
        </ul>
        <DialogCloseFooter />
      </DialogContent>
    </Dialog>
  );
}
