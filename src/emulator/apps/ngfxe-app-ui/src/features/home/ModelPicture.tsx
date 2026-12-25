// SPDX-License-Identifier: MPL-2.0
// A model's picture: its built-in skin's front as the Skins page lists it (the product default's look, or the first;
// its front picture with the phone's frame), on the small stage the thumbnails stand on (`.thumb-stage`: the stage
// colour and its floor), fitted by that frame so the whole phone fills the tile as large as the next model's
// (`../../shared/picture/FramedPicture.tsx`), by its small copy (`../../store/cardPicture.ts`), asked for as the tile
// comes near the window; else the phone drawn as its flash image's thumbnail draws it. The skins
// are the core's (`skins`): the page asks for them where none are listed yet.

import { useEffect, useMemo, useState } from "react";

import { cn } from "@ngfxe/ui-kit/utils";

import { PhoneThumb } from "./PhoneThumb";
import { useApp, useAppStore } from "../../store/context";
import { panelOf } from "../../store/store";
import { useCardPicture } from "../../store/cardPicture";
import { useSkinPicture } from "../../store/skinPicture";
import { cssOf, groundBox } from "../../model/lights/glass";
import { modelLook } from "../../model/skin/library";
import { FramedPicture } from "../../shared/picture/FramedPicture";

/** How far inside the stage's edge the phone stands, CSS pixels. */
const INSET = 3;

/** The tile's hairline, drawn over what stands on it (a ring of the tile itself lies under the picture, hidden): its
 *  box in sight on a card's hover in light, where the stage and the hover's fill meet. The drawn phone's tile too. */
const TILE_LINE =
  "after:pointer-events-none after:absolute after:inset-0 after:rounded-lg after:ring-1 after:ring-border after:ring-inset";

/** The stores a picture already asked for the skins (a page's cards mount together: one asks). */
const asked = new WeakSet<object>();

/** The picture, `size` CSS pixels high, on a stage as wide as the phone (58 % of it). */
export function ModelPicture({ skin, product, size = 96 }: { skin: string; product: string; size?: number }) {
  const store = useAppStore();
  const listed = useApp((s) => s.skins !== null);
  useEffect(() => {
    if (listed || skin === "" || asked.has(store)) return;
    asked.add(store);
    store.getState().refreshSkins();
  }, [store, listed, skin]);
  const packages = useApp((s) => s.skins?.packages);
  const shown = useMemo(() => modelLook(packages ?? [], skin), [packages, skin]);
  const small = useCardPicture(shown?.pkg.id ?? null, shown?.file ?? null, shown?.frame ?? null);
  const whole = useSkinPicture(small === null ? shown?.pkg : null, shown?.file ?? null);
  const url = small?.url ?? whole;
  const [failed, setFailed] = useState<string | null>(null);
  const panel = useApp((s) => {
    const i = s.library?.images.find((x) => x.product === product && x.why === null);
    return i ? panelOf(s.library, i.key) : undefined;
  });
  const w = Math.round(size * 0.58);
  if (shown !== null && url !== null && failed !== url)
    return (
      <span
        className={cn(
          "thumb-stage relative shrink-0 overflow-hidden",
          // a row's thumbnail as the phones' own (`PhoneThumb`)
          size <= 48 ? "rounded-md" : cn("rounded-lg", TILE_LINE),
        )}
        style={{ height: size, width: w }}
        aria-hidden="true"
        data-model-picture={shown.pkg.id}
      >
        <FramedPicture
          url={url}
          frame={shown.frame}
          width={w}
          height={size}
          {...(small === null ? {} : { scale: small.scale })}
          inset={INSET}
          lazy
          {...(shown.glass === null
            ? {}
            : { screen: groundBox(shown.glass.screen), ground: cssOf(shown.glass.ground) })}
          onError={() => {
            if (small === null) setFailed(url);
            else small.failed();
          }}
        />
      </span>
    );
  return <PhoneThumb panel={panel} ok={true} size={size} className={TILE_LINE} />;
}
