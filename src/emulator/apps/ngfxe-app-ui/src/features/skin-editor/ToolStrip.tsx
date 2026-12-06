// SPDX-License-Identifier: MPL-2.0
// The canvas's strip of tools, each with its letter in its tooltip, and after them, while one is in hand, the tool a row
// of the checklist armed (`./CanvasBars.ts`: the bars over the canvas). One toolbar: a stop of Tab, the arrows along it.

import { FLOATING } from "@ngfxe/ui-kit/components/surface";
import { Toolbar, ToolbarButton } from "@ngfxe/ui-kit/components/toolbar";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { focusCanvas } from "./keys";
import { useSession, useSessionStore } from "./session";
import { ROW_TOOLS, TOOLS } from "./CanvasBars";
import { useTarget } from "./target";
import { cn } from "@ngfxe/ui-kit/utils";

export function ToolStrip({ readOnly }: { readOnly: boolean }) {
  const finger = useTarget().control;
  const session = useSessionStore();
  const tool = useSession((s) => s.tool);
  return (
    <div data-canvas-bar="left" className={cn(FLOATING, "pointer-events-auto flex shrink-0 flex-col p-1")}>
      <Toolbar label="Tools" orientation="vertical">
        {[
          ...TOOLS.filter((t) => !readOnly || t.id === "select" || t.id === "hand"),
          // a row's tool, in hand: its slot while it lasts
          ...ROW_TOOLS.filter((t) => t.id === tool),
        ].map((t) => (
          <Tip key={t.id} tip={t.words} {...(t.letter === undefined ? {} : { note: t.letter })} side="right">
            <ToolbarButton
              size="icon-sm"
              className={finger}
              aria-label={t.words}
              aria-keyshortcuts={t.letter}
              pressed={tool === t.id}
              onClick={(e) => {
                session.getState().setTool(t.id);
                // a pointer's press hands the keys to the canvas (a key's press keeps the focus on the strip)
                if (e.detail > 0) focusCanvas();
              }}
            >
              <t.Icon />
            </ToolbarButton>
          </Tip>
        ))}
      </Toolbar>
    </div>
  );
}
