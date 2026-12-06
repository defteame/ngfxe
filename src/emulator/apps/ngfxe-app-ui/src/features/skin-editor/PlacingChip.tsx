// SPDX-License-Identifier: MPL-2.0
// The placing chip at the canvas's foot while a row of the checklist is placed: what is placed and how
// ("Placing 6 · Pen · Corners 4.1 px"), with Skip (N: the row left as it is, the chain on to the next) and Stop
// (Escape: placing ended, back to Select) — the keys' words as buttons, for a finger as for a mouse. One of the canvas
// foot's clusters: their height, their type, their hit areas.

import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { useSession, useSessionStore } from "./session";
import { ROW_TOOLS, TOOLS } from "./CanvasBars";

/** The chip's words: the row placed, the tool that draws it, and the corners a drawing tool rounds new ones to. */
export function chipWords(name: string, tool: string, radius: number | null): string {
  const words = [...TOOLS, ...ROW_TOOLS].find((t) => t.id === tool)?.words;
  const corners =
    tool === "pen" || tool === "rounded"
      ? radius !== null && radius > 0
        ? `Corners ${String(Math.round(radius * 10) / 10)} px`
        : tool === "pen"
          ? "Sharp corners"
          : null
      : null;
  return [`Placing ${name}`, words, corners].filter((w) => w !== undefined && w !== null).join(" · ");
}

/** The placing chip; `onSkip` skips the row placed. Nothing while no row is placed. */
export function PlacingChip({ onSkip }: { onSkip: () => void }) {
  const session = useSessionStore();
  const placing = useSession((s) => s.placing);
  const tool = useSession((s) => s.tool);
  const radius = useSession((s) => s.radius);
  if (placing === null) return null;
  const again = placing.redraw !== undefined;
  return (
    <ControlCluster aria-label="Placing" className="pointer-events-auto" data-placing-chip="">
      <span className="flex items-center px-2.5 text-body whitespace-nowrap" data-placing-words="">
        {chipWords(placing.name, tool, radius)}
      </span>
      {again ? null : (
        <Tip tip={`Skip ${placing.name}`} note="N">
          <ClusterButton aria-keyshortcuts="N" onClick={onSkip}>
            Skip
          </ClusterButton>
        </Tip>
      )}
      <Tip tip="Stop placing" note="Esc">
        <ClusterButton
          aria-keyshortcuts="Escape"
          onClick={() => {
            const st = session.getState();
            st.endPlacing();
            st.setTool("select");
          }}
        >
          Stop
        </ClusterButton>
      </Tip>
    </ControlCluster>
  );
}
