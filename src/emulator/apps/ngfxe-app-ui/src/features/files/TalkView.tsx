// SPDX-License-Identifier: MPL-2.0
// A conversation, oldest first: what came at the one side, what the phone sent at the other, each with when and where it
// is kept (`./SaidView.tsx`). It opens at its last words (`./useOwnScroll.ts`).

import { useMemo } from "react";

import { Thumbs } from "@ngfxe/preview";

import type { Talk } from "../../model/files/personal";
import { useAppStore } from "../../store/context";
import { SaidView } from "./SaidView";
import type { Files } from "./useFiles";

/** A picture's tile in the screen's pixels: its box on a screen of two to one. */
const TILE_PX = 320;

export function TalkView({ f, talk, onOpen }: { f: Files; talk: Talk; onOpen: (id: string) => void }) {
  const store = useAppStore();
  const { phone, pictures } = f;
  const tiles = useMemo(
    () =>
      new Thumbs({
        bytes: (x) => store.getState().fileBytes(phone, x.id),
        decoder: pictures?.decode ?? null,
        side: TILE_PX,
      }),
    [store, phone, pictures],
  );
  return (
    <ol className="flex flex-col gap-2" aria-label="Messages" data-talk-view={talk.id}>
      {talk.said.map((s) => (
        <SaidView key={s.id} f={f} said={s} tiles={tiles} onOpen={onOpen} />
      ))}
    </ol>
  );
}
