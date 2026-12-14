// SPDX-License-Identifier: MPL-2.0
// The picture viewer: one picture large with its record, in a reading dialog. ← and → anywhere in it, the buttons
// beside the picture, a swipe or the strip move through the phone's pictures; Escape closes it. A picture of another
// product type (`same_as`) is titled by that type's model and says whose it is.

import { ChevronLeftIcon, ChevronRightIcon } from "lucide-react";
import { type PointerEvent, type ReactNode, useCallback, useEffect, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { cn } from "@ngfxe/ui-kit/utils";

import { type Phone, pictureWords } from "../../../model/account.ts";
import { useLookups } from "../../../store/hooks.ts";
import { PictureImage, pictureKey } from "./PictureImage.tsx";
import { PictureRecord } from "./PictureRecord.tsx";

/** A swipe's least travel across, CSS pixels. */
const SWIPE = 40;

export function PictureViewer({
  phone,
  at,
  onAt,
  model,
}: {
  phone: Phone;
  /** The shown picture's index in `phone.pictures`; null: closed. */
  at: number | null;
  onAt: (at: number | null) => void;
  model: string;
}): ReactNode {
  const lookups = useLookups();
  const all = phone.pictures;
  const picture = at === null ? undefined : all[at];
  // the type the picture is of, where it is another's: its model and designator, as the gallery says it
  const from = picture?.from ?? null;
  const fromModel = from === null ? null : (lookups.productById.get(from)?.model ?? null);
  const shown = fromModel ?? model;
  const start = useRef<{ x: number; y: number } | null>(null);
  // the dialog's frame, once its portal has drawn it
  const [frame, setFrame] = useState<HTMLElement | null>(null);
  const holdFrame = useCallback((el: HTMLElement | null) => {
    setFrame(el?.closest<HTMLElement>("[data-slot=dialog-content]") ?? null);
  }, []);
  const go = (step: number) => {
    if (at !== null && all.length > 1) onAt((at + step + all.length) % all.length);
  };
  // the arrow keys wherever the focus is in the dialog, its close button too
  useEffect(() => {
    if (frame === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      e.preventDefault();
      go(e.key === "ArrowRight" ? 1 : -1);
    };
    frame.addEventListener("keydown", onKey);
    return () => frame.removeEventListener("keydown", onKey);
  });
  const down = (e: PointerEvent<HTMLDivElement>) => {
    // the picture holds the pointer, so a swipe that ends past its edge is still its own
    e.currentTarget.setPointerCapture(e.pointerId);
    start.current = { x: e.clientX, y: e.clientY };
  };
  const up = (e: PointerEvent<HTMLDivElement>) => {
    const s = start.current;
    start.current = null;
    if (s === null) return;
    const dx = e.clientX - s.x;
    const dy = e.clientY - s.y;
    if (Math.abs(dx) > SWIPE && Math.abs(dx) > Math.abs(dy) * 1.5) go(dx < 0 ? 1 : -1);
  };
  return (
    <Dialog
      open={picture !== undefined}
      onClose={() => onAt(null)}
      title={picture === undefined ? "" : `Nokia ${shown}: ${pictureWords(picture)}`}
      size="reading"
    >
      {picture !== undefined && at !== null ? (
        <div
          ref={holdFrame}
          className="@container flex flex-col gap-3"
          data-testid="viewer"
          data-picture={picture.file}
        >
          <p aria-live="polite" className="text-note text-muted-foreground" data-testid="viewer-place">
            Picture {at + 1} of {all.length}
            {from !== null
              ? `, of ${fromModel === null ? "" : `${fromModel} `}${from}, whose pictures this type shows`
              : ""}
            .
          </p>
          <div className="grid gap-4 @2xl:grid-cols-[minmax(0,1fr)_20rem]">
            <div className="flex items-center gap-2">
              {all.length > 1 ? (
                <Button variant="outline" size="icon-sm" aria-label="Previous picture" onClick={() => go(-1)}>
                  <ChevronLeftIcon aria-hidden="true" />
                </Button>
              ) : null}
              <div
                className="grid aspect-3/4 min-w-0 flex-1 touch-pan-y place-items-center overflow-hidden rounded-lg bg-catalog-picture p-4 select-none"
                data-testid="viewer-picture"
                onPointerDown={down}
                onPointerUp={up}
                onPointerCancel={() => {
                  start.current = null;
                }}
              >
                <PictureImage picture={picture} alt={`Nokia ${shown}, ${pictureWords(picture)}`} large />
              </div>
              {all.length > 1 ? (
                <Button variant="outline" size="icon-sm" aria-label="Next picture" onClick={() => go(1)}>
                  <ChevronRightIcon aria-hidden="true" />
                </Button>
              ) : null}
            </div>
            <PictureRecord picture={picture} self={phone.id} />
          </div>
          {all.length > 1 ? (
            <ul className="flex gap-1.5 overflow-x-auto overscroll-x-contain pb-1" aria-label="Every picture">
              {all.map((p, i) => (
                <li key={pictureKey(p)} className="shrink-0">
                  <button
                    type="button"
                    aria-label={`Picture ${i + 1}: ${pictureWords(p)}`}
                    aria-current={i === at}
                    onClick={() => onAt(i)}
                    className={cn(
                      interactive({ focus: "outside", icon: "none" }),
                      "block h-row-image w-12 overflow-hidden rounded-md border bg-catalog-picture p-0.5 transition-colors duration-(--dur-fast) hover:border-edge-hover aria-[current=true]:border-selected-border aria-[current=true]:hover:border-selected-border",
                    )}
                  >
                    <PictureImage picture={p} alt="" />
                  </button>
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      ) : null}
    </Dialog>
  );
}
