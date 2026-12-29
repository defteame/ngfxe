// SPDX-License-Identifier: MPL-2.0
// The picture of a phone's own keyboard for its close up: the view of its skin whose side is `keyboard`
// (`docs/formats/skin.md#a-keyboard-by-itself`), the keyboard laid flat with its keys' outlines on it. A skin without
// one has no such arrangement.

import { useEffect, useMemo, useState } from "react";

import type { Core, Skin, SkinView } from "../../../core/types";
import type { CloseUpPhoto } from "../../../model/skin/closeUp";
import { keyboardView } from "../../../model/skin/photoPresenter";

export interface KeyboardPhoto {
  readonly photo: CloseUpPhoto;
  readonly view: SkinView;
  /** Its address; null until it is there. */
  readonly url: string | null;
}

/** The keyboard's outlines in shares of the part of the picture that is shown. */
function photoOf(view: SkinView): CloseUpPhoto {
  const [x, y, w, h] = view.frame;
  return {
    wide: w / h,
    keys: view.keys.map(({ key, outline }) => ({
      key,
      ring: outline.chords.map(([px, py]) => [(px - x) / w, (py - y) / h] as const),
    })),
  };
}

/** The keyboard's picture in `skin` as the phone stands, fetched once it is `wanted`; null where the skin has none, or
 *  one that cannot load. */
export function useKeyboardPhoto(
  core: Pick<Core, "skinUrl">,
  skin: Skin | null,
  pose: number,
  wanted: boolean,
): KeyboardPhoto | null {
  const view = useMemo(() => (skin === null ? undefined : keyboardView(skin, pose)), [skin, pose]);
  const [came, setCame] = useState<{ view: SkinView; url: string | null } | null>(null);
  useEffect(() => {
    if (skin === null || view === undefined || !wanted) return;
    let gone = false;
    const done = (url: string | null) => {
      if (!gone) setCame({ view, url });
    };
    core.skinUrl(skin, view).then(done, () => {
      done(null);
    });
    return () => {
      gone = true;
    };
  }, [core, skin, view, wanted]);
  return useMemo(() => {
    if (view === undefined) return null;
    const own = came?.view === view ? came : null;
    if (own?.url === null) return null;
    return { photo: photoOf(view), view, url: own?.url ?? null };
  }, [came, view]);
}
