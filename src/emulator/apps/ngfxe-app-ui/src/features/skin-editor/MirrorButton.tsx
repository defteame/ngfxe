// SPDX-License-Identifier: MPL-2.0
// Mirror mode's split button over the canvas (`./CanvasBars.ts`): its one part turns mirror mode on and off (M), its ▾
// opens the mirror's popover — the switch, the axis and what mirrors the selection (`./MirrorPanel.tsx`).

import { ChevronDownIcon } from "lucide-react";
import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Popover, PopoverContent, PopoverTrigger } from "@ngfxe/ui-kit/components/popover";
import { ToolbarItem } from "@ngfxe/ui-kit/components/toolbar";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { MirrorPanel } from "./MirrorPanel";
import { useSession, useSessionStore } from "./session";

export function MirrorButton() {
  const session = useSessionStore();
  const mirror = useSession((s) => s.mirror);
  return (
    <ControlCluster data-split="mirror">
      <Tip tip="Mirror: edit both sides of the axis together" note="M">
        <ToolbarItem>
          <ClusterButton
            aria-pressed={mirror}
            aria-keyshortcuts="M"
            onClick={() => {
              session.getState().setMirror(!mirror);
            }}
          >
            Mirror
          </ClusterButton>
        </ToolbarItem>
      </Tip>
      <Popover>
        <PopoverTrigger>
          <ToolbarItem>
            <ClusterButton shape="menu" aria-label="Mirror options">
              <ChevronDownIcon />
            </ClusterButton>
          </ToolbarItem>
        </PopoverTrigger>
        <PopoverContent title="Mirror" align="start" className="w-80">
          <MirrorPanel />
        </PopoverContent>
      </Popover>
    </ControlCluster>
  );
}
