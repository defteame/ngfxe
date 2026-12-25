// SPDX-License-Identifier: MPL-2.0
// A skin's tile: the front picture of one of its looks on the small stage Home's phone cards stand on (`.thumb-stage`:
// the stage colour and its floor), fitted by the phone's frame in it (`../../shared/picture/FramedPicture.tsx`): a
// built-in skin's from beside the page (a card's by its small copy, `useCardPicture`), a person's own from the core
// (`useSkinPicture`). Without a picture: the phone drawn (a generic look, in its swatch's colour), a picture's mark (a
// look this version cannot draw, a picture not to be had), or for a skin this version cannot use, a warning captioned
// "Can't be shown". Decorative: the card's words say what it is.

import { ImageIcon, TriangleAlertIcon } from "lucide-react";
import { useState } from "react";

import type { SkinEntry, SkinPackage } from "@ngfxe/core";
import { cn } from "@ngfxe/ui-kit/utils";

import { CARD_TILE } from "../../core/cards";
import { cssOf, groundBox } from "../../model/lights/glass";
import { swatchColour } from "../../model/skin/library";
import { FramedPicture } from "../../shared/picture/FramedPicture";
import { PhoneGlyph } from "../../shared/picture/PhoneGlyph";
import { useCardPicture } from "../../store/cardPicture";
import { useSkinPicture } from "../../store/skinPicture";

/** How far inside the tile's edge a picture stands, CSS pixels (as on a phone card). */
const INSET = 3;

/** The tile: `pkg` the skin (none: one the library no longer lists), `look` the look shown, `file` its picture
 *  (`lookFront`), `size` its height in CSS pixels (its width 58 % of it, as a phone card's picture). The picture is
 *  fitted by the phone's frame where the look names one, else whole, and shows only once its size is known. `bare`:
 *  no stage of its own (it stands on a larger one); `label`: the picture named (an image, not a decoration). */
export function SkinTile({
  pkg,
  look,
  file,
  size,
  bare = false,
  label,
  className,
}: {
  pkg: SkinPackage | null;
  look: SkinEntry | undefined;
  file: string | null;
  size: number;
  bare?: boolean;
  label?: string;
  className?: string;
}) {
  const w = Math.round(size * 0.58);
  // the frame applies to the look's own front alone (with none, the whole picture)
  const own = look?.front != null && look.front === file;
  const frame = own ? (look.frame ?? null) : null;
  // a built-in skin's small copy, where the tile is no larger than a card's
  const small = useCardPicture(pkg?.built_in === true && size <= CARD_TILE ? pkg.id : null, file, frame);
  const whole = useSkinPicture(small === null ? pkg : null, file);
  const url = small?.url ?? whole;
  const [failed, setFailed] = useState<string | null>(null);
  const picture = url !== null && failed !== url;
  // a monochrome phone's empty glass beneath its window
  const glass = own ? (look.glass ?? null) : null;
  // no phone stands on it (a skin that cannot be shown, a picture not had): the stage without its floor
  const empty = !picture && look?.kind !== "generic";
  return (
    <span
      {...(label === undefined ? { "aria-hidden": true } : { role: "img", "aria-label": label })}
      data-skin-tile={look?.id ?? ""}
      data-tile-empty={empty ? "" : undefined}
      className={cn(
        "relative flex shrink-0 items-center justify-center overflow-hidden rounded-lg",
        bare ? "" : "thumb-stage",
        className,
      )}
      style={{ height: size, width: w }}
    >
      {picture ? (
        <FramedPicture
          url={url}
          frame={frame}
          width={w}
          height={size}
          {...(small === null ? {} : { scale: small.scale })}
          inset={INSET}
          lazy={small !== null}
          {...(glass === null ? {} : { screen: groundBox(glass.screen), ground: cssOf(glass.ground) })}
          onError={() => {
            if (small === null) setFailed(url);
            else small.failed();
          }}
        />
      ) : look === undefined && pkg !== null && pkg.findings.length > 0 ? (
        <span className="flex flex-col items-center gap-1.5 px-1 text-center" data-skin-tile-unusable="">
          <TriangleAlertIcon className="size-icon text-warning" strokeWidth={1.75} />
          <span className="text-note text-balance text-muted-foreground">Can&apos;t be shown</span>
        </span>
      ) : look?.kind === "generic" ? (
        <PhoneGlyph body={swatchColour(look.swatch)} className="h-3/4" />
      ) : (
        <ImageIcon className="size-icon text-muted-foreground" strokeWidth={1.75} />
      )}
    </span>
  );
}
