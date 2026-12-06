// SPDX-License-Identifier: MPL-2.0
// The snapping's split button over the canvas (`./CanvasBars.ts`): its one part turns snapping on and off, its ▾ opens
// what snaps — the shapes' edges and middles, the view's centre line — with how to hold it off for one drag.

import { ChevronDownIcon } from "lucide-react";
import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Menu, MenuCheckboxItem, MenuContent, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { ToolbarItem } from "@ngfxe/ui-kit/components/toolbar";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { useTouch } from "../../shared/layout/touch";
import { useSession, useSessionStore } from "./session";
import { SNAP_OFF_WORDS } from "./CanvasBars";
import { touchWords } from "./touchWords";

/** The snapping's split button: on while anything snaps; turned on, both kinds snap again. */
export function SnapButton() {
  const session = useSessionStore();
  const snapping = useSession((s) => s.snapping);
  const on = snapping.shapes || snapping.centre;
  const touch = useTouch();
  return (
    <ControlCluster data-split="snap">
      <Tip tip="Snap to shapes' edges and middles, and the centre line" note="Ctrl: off">
        <ToolbarItem>
          <ClusterButton
            aria-pressed={on}
            onClick={() => {
              const st = session.getState();
              st.setSnapping({ ...st.snapping, shapes: !on, centre: !on });
            }}
          >
            Snap
          </ClusterButton>
        </ToolbarItem>
      </Tip>
      <Menu>
        <MenuTrigger>
          <ToolbarItem>
            <ClusterButton shape="menu" aria-label="What snaps">
              <ChevronDownIcon />
            </ClusterButton>
          </ToolbarItem>
        </MenuTrigger>
        <MenuContent title="What snaps" align="start" className="max-w-72">
          <MenuCheckboxItem
            checked={snapping.shapes}
            onSelect={(e?: Event) => {
              // a dropdown stays open (its select event held): the other switch is a press away
              e?.preventDefault();
              const st = session.getState();
              st.setSnapping({ ...st.snapping, shapes: !st.snapping.shapes });
            }}
          >
            Shapes
          </MenuCheckboxItem>
          <MenuCheckboxItem
            checked={snapping.centre}
            onSelect={(e?: Event) => {
              e?.preventDefault();
              const st = session.getState();
              st.setSnapping({ ...st.snapping, centre: !st.snapping.centre });
            }}
          >
            Centre line
          </MenuCheckboxItem>
          <p className="px-2 pb-1.5 text-note text-muted-foreground" data-snapping-note="">
            {touch ? touchWords(SNAP_OFF_WORDS) : SNAP_OFF_WORDS}
          </p>
        </MenuContent>
      </Menu>
    </ControlCluster>
  );
}
