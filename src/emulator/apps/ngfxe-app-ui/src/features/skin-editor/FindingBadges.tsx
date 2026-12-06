// SPDX-License-Identifier: MPL-2.0
// The findings' numbered badges on the picture (`./findings.ts`): beside a shape's top right corner, off its mark;
// under a finger a finger's target, further out so that the corner's mark stays the corner's.

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { cn } from "@ngfxe/ui-kit/utils";
import { useTouch } from "../../shared/layout/touch";
import { extentOf } from "../../model/skin-edit/geom";
import { docNow, useSession } from "./session";
import type { Drawn } from "./shapes";
import { toScreen, type CanvasView, type Pair } from "./viewport";
import { findingWords, marked, NONE, spokenWords } from "./findings";

/** How far out from its shape's top right corner a badge's middle stands, each way, screen pixels: a mouse's; a
 *  finger's, past the reach of the badge's 44 px target. */
const OUT_PX = { mouse: 12, finger: 24 } as const;

/** The badges of the findings on the picture: each its number, beside its shape's top right on the screen; a press
 *  shows the finding (`onShow`). An error's solid, a note's outlined. */
export function FindingBadges({
  shapes,
  v,
  box,
  onShow,
}: {
  shapes: readonly Drawn[];
  v: CanvasView;
  box: Pair;
  onShow: (i: number) => void;
}) {
  const findings = useSession((s) => s.checked?.result.findings ?? NONE);
  const looks = useSession((s) => docNow(s).manifest.looks);
  const view = useSession((s) => s.view);
  const open = useSession((s) => s.findingsOpen);
  const finger = useTouch();
  const out = finger ? OUT_PX.finger : OUT_PX.mouse;
  const spokenOf = (f: (typeof findings)[number] | undefined) =>
    f === undefined ? "" : spokenWords(findingWords(f, looks));
  return (
    <>
      {marked(findings, view, shapes, open).map((m) => {
        const e = extentOf(m.shape.outline);
        const [cx, cy] = toScreen(v, [e[2], e[1]], box);
        const [x, y] = [cx + out, cy - out];
        return (
          <button
            key={m.n}
            type="button"
            // its name the drawer's words, spoken: no code marks read out
            aria-label={`Finding ${String(m.n)}: ${spokenOf(findings[m.n - 1])}`}
            className={cn(
              // under a finger a finger's target round the badge, the badge drawn as it is, its ring apart from it
              interactive({ focus: "apart", icon: "none", dim: false }),
              "absolute flex -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full",
              finger && "min-h-target min-w-target",
              // the badge's own fill a step under the pointer: the destructive action's steps, a card's on a note
              m.error
                ? "hover:*:bg-destructive-hover pressed:*:bg-destructive-pressed"
                : "hover:*:overlay-card-hover pressed:*:overlay-card-pressed",
            )}
            style={{ left: x, top: y }}
            data-finding-badge={String(m.n)}
            data-finding={m.error ? "error" : "note"}
            onPointerDown={(ev) => {
              // the badge's press is its own, never the canvas's
              ev.stopPropagation();
            }}
            onClick={() => {
              onShow(m.n - 1);
            }}
          >
            <span
              className={cn(
                "flex h-4.5 min-w-4.5 items-center justify-center rounded-full border px-1 text-micro tabular-nums shadow-menu",
                m.error
                  ? "border-destructive bg-destructive text-destructive-foreground"
                  : "border-warning bg-card text-foreground",
              )}
            >
              {m.n}
            </span>
          </button>
        );
      })}
    </>
  );
}
