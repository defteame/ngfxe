// SPDX-License-Identifier: MPL-2.0
// The view's menu over the canvas (`./CanvasBars.ts`): the layers shown — the frame, the screens, the keys, the caps,
// the lights and the moves — each switched on and off, and the ground the picture lies on.

import { ChevronDownIcon } from "lucide-react";
import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { ToolbarItem } from "@ngfxe/ui-kit/components/toolbar";

import { useSession, useSessionStore } from "./session";
import { LAYER_WORDS, LAYERS } from "./shapes";
import { GROUNDS } from "./CanvasBars";

/** The view's menu; as a dropdown it stays open as a layer is switched, so the next is a press away. */
export function ViewMenu() {
  const session = useSessionStore();
  const layers = useSession((s) => s.layers);
  const ground = useSession((s) => s.ground);
  return (
    <ControlCluster>
      <Menu>
        <MenuTrigger>
          <ToolbarItem>
            <ClusterButton aria-label="View">
              View
              <ChevronDownIcon />
            </ClusterButton>
          </ToolbarItem>
        </MenuTrigger>
        <MenuContent title="View" align="end" className="max-w-72">
          <MenuLabel>Layers</MenuLabel>
          {LAYERS.map((l) => (
            <MenuCheckboxItem
              key={l}
              checked={layers[l]}
              onSelect={(e?: Event) => {
                e?.preventDefault();
                session.getState().showLayer(l, !session.getState().layers[l]);
              }}
            >
              {LAYER_WORDS[l]}
            </MenuCheckboxItem>
          ))}
          <MenuSeparator />
          <MenuLabel>Ground</MenuLabel>
          <MenuRadioGroup
            value={ground}
            onValueChange={(g) => {
              const chosen = GROUNDS.find((x) => x.ground === g);
              if (chosen !== undefined) session.getState().setGround(chosen.ground);
            }}
          >
            {GROUNDS.map((g) => (
              <MenuRadioItem key={g.ground} value={g.ground}>
                {g.words}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuContent>
      </Menu>
    </ControlCluster>
  );
}
