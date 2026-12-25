// SPDX-License-Identifier: MPL-2.0
// The small copy of a built-in skin's front picture, which every card shows in its place (Home's models and phones, the
// Skins page's tiles): the whole pictures are about a megabyte each, and only the phone's own page shows one at its size.

import { useMemo, useState } from "react";

import type { SkinRect } from "@ngfxe/core";

import { useCore } from "./context";

/** A small copy: its address, its size as a part of the picture's, and what to call when it does not load. */
export interface CardPicture {
  url: string;
  scale: number;
  failed: () => void;
}

/** The small copy of the picture `file` of the built-in package `id`, the phone in `frame`; null where there is none
 *  (a person's own skin: `id` null; a drawing), or once it did not load: the card then shows the picture itself. */
export function useCardPicture(id: string | null, file: string | null, frame: SkinRect | null): CardPicture | null {
  const core = useCore();
  const [gone, setGone] = useState<string | null>(null);
  return useMemo(() => {
    const c = id === null || file === null || frame === null ? null : core.skinCard(id, file, frame);
    if (c === null || c.url === gone) return null;
    return {
      ...c,
      failed: () => {
        setGone(c.url);
      },
    };
  }, [core, id, file, frame, gone]);
}
