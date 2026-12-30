// SPDX-License-Identifier: MPL-2.0
// That the page started this phone again by itself, its browser having closed the page while it ran
// (`../../../store/closedPage.ts`) or its core having lost its second worker (`../../../store/store.ts`): news of the
// app, said where its bar says news and for as long. On a larger window that is the status bar's line. A phone's bar
// has the words over its meters meanwhile, moving none of them (`../shell/PhoneStatusLine.tsx`). Where the page's bar
// has no line of words (a rail, a narrow status bar) they stand beside the phone, on nothing of it, or are left out:
// the phone neither moves nor changes its size for them.

import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { cn } from "@ngfxe/ui-kit/utils";
import { saysBack } from "../../../model/status/status";
import type { Room } from "../../../model/skin/layout";
import type { Box, Scene } from "../../../model/skin/scene";
import { useApp } from "../../../store/context";

/** Whether the last word is that. */
export function useSaysBack(): boolean {
  return useApp((s) => saysBack(s.notice?.text));
}

/** The widths its words are tried at beside the phone, CSS pixels, and the height they have at the narrowest. */
const WIDTHS = [220, 180, 140] as const;
const HEIGHT = 104;

/** The words' place beside the phone at the stage's foot, `inset` from the edges and above what is said there (`foot`
 *  px), as far from the phone and all that stands beside it (`scene`) as from the edge; null where there is no room. */
export function besidePhone(
  scene: Pick<Scene, "w">,
  room: Pick<Room, "width" | "height">,
  inset: number,
  foot: number,
): Box | null {
  const w = WIDTHS.find((w) => w + 2 * inset <= (room.width - scene.w) / 2);
  const y = room.height - foot - inset - HEIGHT;
  return w === undefined || y < inset ? null : { x: inset, y, w, h: HEIGHT };
}

/** The words `at` that place; they are read out by the bar. */
export function BackNote({ at }: { at: Box | null }) {
  const text = useApp((s) => s.notice?.text);
  if (at === null) return null;
  return (
    <div
      className="pointer-events-none absolute z-(--z-raised) flex items-end"
      style={{
        left: `${String(at.x)}px`,
        top: `${String(at.y)}px`,
        width: `${String(at.w)}px`,
        height: `${String(at.h)}px`,
      }}
      aria-hidden="true"
    >
      <span className={cn(FLOATING, "px-3 py-2 text-note text-pretty")} data-hint="back" data-toast-clear="">
        {text}
      </span>
    </div>
  );
}
