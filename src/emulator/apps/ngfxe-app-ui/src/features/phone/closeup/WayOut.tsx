// SPDX-License-Identifier: MPL-2.0
// The way out of a computer's full screen, for a while at the window's top right corner, where no phone has a key
// (`./useFullScreen.ts`).

import { Minimize2Icon } from "lucide-react";

import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Kbd } from "@ngfxe/ui-kit/components/form";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { useAppStore } from "../../../store/context";
import { setImmersiveFrom } from "../immersive";

/** `esc`: the phone has an Esc key, which the computer's is outside full screen. */
export function WayOut({ esc }: { esc: boolean }) {
  const store = useAppStore();
  return (
    <ControlCluster
      className="absolute top-(--chrome-inset) right-(--chrome-inset) z-(--z-chrome)"
      data-way-out=""
      onPointerDown={(e) => {
        e.stopPropagation();
      }}
    >
      <Tip tip="The phone's own Esc is its key left of 1" off={!esc}>
        <ClusterButton
          onClick={() => {
            setImmersiveFrom(store.getState(), false);
          }}
        >
          <Minimize2Icon aria-hidden="true" />
          Leave full screen
          <Kbd>Esc</Kbd>
        </ClusterButton>
      </Tip>
    </ControlCluster>
  );
}
