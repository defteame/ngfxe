// SPDX-License-Identifier: MPL-2.0
// The canvas's foot, from the strip's edge to the canvas's: at its left what it is handed (the placing chip,
// `./PlacingChip.tsx`) and, where the person works by touch, the latches for the keys a finger cannot hold (No snap,
// Constrain: `./latches.ts`) and the steps from point to point; at its right the zoom, one unit (`− Fit ratio +`). The
// pointer's readout is the editor's status line's (`./Readout.tsx`); the layers and the ground are the view's menu's
// (`./ViewMenu.tsx`).

import { ChevronLeftIcon, ChevronRightIcon } from "lucide-react";
import type { ReactNode } from "react";

import { ClusterButton, ControlCluster, ZoomCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";

import { useTouch } from "../../shared/layout/touch";
import { latchesOf, useLatches } from "./latches";
import { useSessionStore } from "./session";
import { ZOOM_STEP, zoomWords, type CanvasView } from "./viewport";

/** The canvas's foot: `start` at its left, from `left` (the strip's edge, CSS pixels) to `right` (from the canvas's
 *  right edge: a side panel shown over the canvas); the zoom of `v`,
 *  its buttons the canvas's (`onZoom`: by a factor about the canvas's middle; `onFit`); under a finger the latches
 *  and the steps (`onStep`: the next point, or the one before, of the tool in hand). */
export function CanvasFoot({
  start,
  left,
  right = 12,
  v,
  onZoom,
  onFit,
  onStep,
}: {
  start?: ReactNode;
  left: number;
  right?: number;
  v: CanvasView;
  onZoom: (factor: number) => void;
  onFit: () => void;
  onStep?: ((dir: 1 | -1) => void) | undefined;
}) {
  const touch = useTouch();
  const session = useSessionStore();
  const noSnap = useLatches((l) => l.noSnap);
  const constrain = useLatches((l) => l.constrain);
  return (
    <div
      className="pointer-events-none absolute bottom-3 flex flex-wrap-reverse items-end justify-between gap-2"
      style={{ left, right }}
      data-canvas-foot=""
      data-canvas-bar="bottom"
    >
      <div className="flex min-w-0 flex-wrap-reverse items-end gap-2">
        {start}
        {touch && onStep !== undefined ? (
          <div className="pointer-events-auto flex items-center gap-2" data-touch-latches="">
            <ControlCluster aria-label="Latches">
              <Tip tip="Snapping off (like holding Ctrl)">
                <ClusterButton
                  aria-pressed={noSnap}
                  onClick={() => {
                    latchesOf(session).setState({ noSnap: !noSnap });
                  }}
                >
                  No snap
                </ClusterButton>
              </Tip>
              <Tip tip="Drags constrained (like holding Shift)">
                <ClusterButton
                  aria-pressed={constrain}
                  onClick={() => {
                    latchesOf(session).setState({ constrain: !constrain });
                  }}
                >
                  Constrain
                </ClusterButton>
              </Tip>
            </ControlCluster>
            <ControlCluster aria-label="Steps from point to point">
              <ClusterButton
                aria-label="Previous point"
                onClick={() => {
                  onStep(-1);
                }}
              >
                <ChevronLeftIcon />
              </ClusterButton>
              <span aria-hidden="true" className="flex items-center px-1.5 text-note text-muted-foreground">
                Point
              </span>
              <ClusterButton
                aria-label="Next point"
                onClick={() => {
                  onStep(1);
                }}
              >
                <ChevronRightIcon />
              </ClusterButton>
            </ControlCluster>
          </div>
        ) : null}
      </div>
      <ZoomCluster
        className="pointer-events-auto ml-auto"
        out={{
          label: "Zoom out",
          onClick: () => {
            onZoom(1 / ZOOM_STEP);
          },
        }}
        in={{
          label: "Zoom in",
          onClick: () => {
            onZoom(ZOOM_STEP);
          },
        }}
      >
        <ClusterButton aria-pressed={v.fit} onClick={onFit}>
          Fit
        </ClusterButton>
        <span className="flex min-w-14 items-center justify-center px-1 text-note tabular-nums" data-zoom-words="">
          {zoomWords(v.zoom)}
        </span>
      </ZoomCluster>
    </div>
  );
}
