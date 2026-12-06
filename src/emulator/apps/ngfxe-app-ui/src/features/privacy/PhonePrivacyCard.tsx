// SPDX-License-Identifier: MPL-2.0
// The privacy notice in the phone's view, once: a browser that was shown it nowhere (a person who came by a *Try it*
// link) gets it as a compact card with × (Close). Being shown marks it seen (`../../store/privacy.ts`), closed or not.
// It covers neither the phone's screen nor its keys (`../../model/privacy/card.ts`): beside the phone at the stage's
// top left where there is room, else above the stage, the phone fitted into what is left until it is closed (`onAbove`:
// the room it takes). It never takes the keyboard: the phone keeps it.

import { ShieldCheckIcon, XIcon } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { SectionLabel } from "@ngfxe/ui-kit/components/section-label";
import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { PRIVACY_TITLE, privacyNotice } from "../../model/privacy/notice";
import { cn } from "@ngfxe/ui-kit/utils";
import { CARD, cardPlace, type CardPlace } from "../../model/privacy/card";
import { countsOffered, privacyPlace } from "../../model/privacy/place";
import { useApp, useAppStore } from "../../store/context";

/** The room kept round the card above the stage, CSS pixels: under the top bar and over the stage. */
const ABOVE_GAPS = { top: CARD.inset, bottom: 4 } as const;

export function PhonePrivacyCard({
  beside,
  onAbove,
}: {
  /** The free width at the phone's left, CSS pixels, with the stage that many pixels taller. */
  beside: (extra: number) => number;
  /** The room the card takes above the stage, CSS pixels (0: beside the phone, or gone); a stable function (a state
   *  setter). */
  onAbove: (px: number) => void;
}) {
  const store = useAppStore();
  const place = privacyPlace();
  const session = useApp((s) => s.phone?.session ?? -1);
  // shown or not, decided once for this phone's view (and noted seen when it is); the desktop app shows none
  const [shown, setShown] = useState(() => place !== "desktop" && store.getState().privacyCardFor(session));
  const [at, setAt] = useState<CardPlace | null>(null);
  const [height, setHeight] = useState(0);
  const card = useRef<HTMLElement>(null);
  const above = height + ABOVE_GAPS.top + ABOVE_GAPS.bottom;
  const where = shown ? cardPlace(beside, at, above) : null;
  // where it stands follows the stage as laid out, with a margin (`../../model/privacy/card.ts`), never back and forth
  if (where !== null && where.place !== at) setAt(where.place);
  // its height while above the stage, as laid out (its words wrap with the window's width)
  useLayoutEffect(() => {
    const el = card.current;
    if (!shown || at !== "above" || el === null) return;
    const update = () => {
      setHeight(el.offsetHeight);
    };
    update();
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(update) : undefined;
    ro?.observe(el);
    return () => {
      ro?.disconnect();
    };
  }, [shown, at]);
  const taken = shown && at === "above" && height > 0 ? above : 0;
  useLayoutEffect(() => {
    onAbove(taken);
    return () => {
      onAbove(0);
    };
  }, [onAbove, taken]);
  if (!shown || place === "desktop" || at === null) return null;
  const notice = privacyNotice(place, countsOffered());
  return (
    <section
      ref={card}
      aria-labelledby="ngfxe-privacy-card-h"
      className={cn(
        FLOATING,
        "pointer-events-auto absolute z-(--z-raised) flex flex-col gap-1.5 p-3 text-body",
        at === "beside" ? "top-3 left-3" : "right-3 bottom-full left-3 max-w-[40rem]",
      )}
      style={
        at === "beside" && where !== null ? { width: `${where.width}px` } : { marginBottom: `${ABOVE_GAPS.bottom}px` }
      }
      data-privacy-card={place}
      data-privacy-at={at}
    >
      <div className="flex items-center gap-2">
        <ShieldCheckIcon aria-hidden="true" className="size-icon-sm shrink-0 text-muted-foreground" />
        <SectionLabel asChild>
          <h2 id="ngfxe-privacy-card-h">{PRIVACY_TITLE}</h2>
        </SectionLabel>
        <Button
          variant="ghost"
          size="icon-sm"
          className="-my-1.5 -mr-1.5 ml-auto"
          aria-label="Close"
          data-privacy-close=""
          onClick={() => {
            setShown(false);
          }}
        >
          <XIcon />
        </Button>
      </div>
      <p className="text-muted-foreground">
        <span className="text-foreground">{notice.lead}</span> {notice.rest}
      </p>
    </section>
  );
}
