// SPDX-License-Identifier: MPL-2.0
// The notices the immersive view held (the kit's `notify`: none is drawn over the phone on the whole screen; the menu's
// toggle and the bars' handle count them): at the menu's top, newest first, each with its words and action; seen as the
// menu shows them, dropped by Clear (and with the phone's view).

import { useEffect, useId } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { keepDesignators } from "@ngfxe/ui-kit/components/designators";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { notify, seeHeldNotices, useHeldNotices } from "@ngfxe/ui-kit/components/sonner";

/** How many held notices the menu lists (the newest; the rest counted). */
const HELD_SHOWN = 5;

export function HeldNotices() {
  const { notices, unseen } = useHeldNotices();
  const id = useId();
  // shown: seen (the badge's count to none)
  useEffect(() => {
    if (unseen > 0) seeHeldNotices();
  }, [unseen]);
  if (notices.length === 0) return null;
  const shown = notices.slice(-HELD_SHOWN).reverse();
  return (
    <section
      aria-labelledby={id}
      className="flex shrink-0 flex-col gap-1 pt-4 px-sheet pb-4 hairline-b"
      data-held-list=""
    >
      <SectionHead
        titleId={id}
        actions={
          <Button
            variant="ghost"
            size="sm"
            pull="end"
            onClick={() => {
              seeHeldNotices(true);
            }}
          >
            Clear
          </Button>
        }
      >
        Notices
      </SectionHead>
      <ul className="flex flex-col gap-2">
        {shown.map((n) => (
          <li key={n.id} className="flex items-start gap-2 text-body" data-held-notice={n.kind}>
            <span className="min-w-0 flex-1">
              <span className="block">{keepDesignators(n.title)}</span>
              {n.description !== null ? (
                <span className="block text-note text-muted-foreground">{n.description}</span>
              ) : null}
            </span>
            {n.action !== null ? (
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  n.action?.onClick();
                  notify.dismiss(n.id);
                }}
              >
                {n.action.label}
              </Button>
            ) : null}
          </li>
        ))}
      </ul>
      {notices.length > HELD_SHOWN ? (
        <p className="text-note text-muted-foreground">{`and ${String(notices.length - HELD_SHOWN)} more`}</p>
      ) : null}
    </section>
  );
}
