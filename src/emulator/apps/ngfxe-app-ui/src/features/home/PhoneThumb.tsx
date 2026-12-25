// SPDX-License-Identifier: MPL-2.0
// A phone's thumbnail: the front picture of the picture look it chose (`skin`; none: its default) cut to the phone's
// frame (`frame`, picture pixels) and fitted to the box (a built-in look's by its small copy, `useCardPicture`; loaded
// lazily), on a small stage (`.thumb-stage`: the stage colour and its floor; the pictures are cutouts) with a dark
// screen beneath its display (a monochrome one: its empty glass); a drawn-phone glyph on the same stage where there is
// no picture; a warning where the image cannot run.

import { TriangleAlertIcon } from "lucide-react";
import { useEffect, useState } from "react";

import type { Panel, Skin, SkinView } from "../../core/types";
import { cn } from "@ngfxe/ui-kit/utils";
import { groundBox, groundUnlit } from "../../model/lights/glass";
import { defaultPhoto } from "../../model/skin/shown";
import { FramedPicture } from "../../shared/picture/FramedPicture";
import { PhoneGlyph } from "../../shared/picture/PhoneGlyph";
import { useCardPicture } from "../../store/cardPicture";
import { useCore } from "../../store/context";

/** The picture's URL from the core (a file beside the page; a data URL from the demo core): `view`'s of `skin`. */
function useSkinUrl(skin: Skin | undefined, view: SkinView | undefined): string | null {
  const core = useCore();
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!skin || !view) return;
    let live = true;
    core.skinUrl(skin, view).then(
      (u) => {
        if (live) setUrl(u);
      },
      () => {
        if (live) setUrl(null);
      },
    );
    return () => {
      live = false;
    };
  }, [core, skin, view]);
  return skin && view ? url : null;
}

export function PhoneThumb({
  panel,
  skin = "",
  ok,
  size,
  className,
}: {
  panel: Panel | undefined;
  /** The look it chose (`package/look`), as its options keep it; "" for its default. */
  skin?: string;
  ok: boolean;
  /** The box's height, CSS pixels (its width 58 % of it). */
  size: number;
  className?: string;
}) {
  // the picture look it chose (a phone instance's), else its default; that look's default view
  const shown = panel?.face ? defaultPhoto(panel.face, skin) : null;
  const ground = panel?.face ? groundUnlit(panel.face) : null;
  // a built-in look's front by its small copy, as every card shows it
  const skinShown = shown?.skin;
  const front = skinShown?.views.find((v) => v.side === "front");
  const carded = shown && skinShown?.installed !== true && front?.id === shown.view.id;
  const small = useCardPicture(
    carded ? shown.skin.package : null,
    carded ? shown.view.file : null,
    carded ? shown.view.frame : null,
  );
  const whole = useSkinUrl(small === null ? shown?.skin : undefined, shown?.view);
  const url = small?.url ?? whole;
  const [failed, setFailed] = useState(false);
  const w = Math.round(size * 0.58);
  const photo =
    shown && url !== null && !failed ? (
      <FramedPicture
        url={url}
        frame={shown.view.frame}
        width={w}
        height={size}
        size={shown.view.size}
        {...(small === null ? {} : { scale: small.scale })}
        screen={ground === null ? shown.screen : groundBox(shown.screen)}
        ground={ground ?? undefined}
        lazy
        onError={() => {
          if (small === null) setFailed(true);
          else small.failed();
        }}
      />
    ) : null;
  return (
    <div
      className={cn(
        // a row's thumbnail a control's corner, a card's or a page's picture a card's
        "thumb-stage relative shrink-0 overflow-hidden",
        size <= 48 ? "rounded-md" : "rounded-lg",
        photo ? null : "grid place-items-center",
        className,
      )}
      style={{ width: `${w}px`, height: `${size}px` }}
      aria-hidden="true"
    >
      {photo ??
        (ok ? (
          <PhoneGlyph className="h-[78%]" />
        ) : (
          <TriangleAlertIcon className="size-1/3 text-destructive/80" strokeWidth={1.75} />
        ))}
    </div>
  );
}
