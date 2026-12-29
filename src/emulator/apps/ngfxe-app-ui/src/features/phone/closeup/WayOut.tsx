// SPDX-License-Identifier: MPL-2.0
// The way out of a computer's full screen, for a while at the window's top right corner, where no phone has a key
// (`./useFullScreen.ts`).

import { Minimize2Icon } from "lucide-react";

import { ClusterButton, ControlCluster } from "@ngfxe/ui-kit/components/control-cluster";
import { Kbd } from "@ngfxe/ui-kit/components/form";
import { inDesktop } from "../../../core/env";
import { useAppStore } from "../../../store/context";
import { setImmersiveFrom } from "../immersive";

/** `esc`: the phone has an Esc key, which the computer's is: held, that leaves a browser's full screen. */
export function WayOut({ esc }: { esc: boolean }) {
  const store = useAppStore();
  const key = !esc ? "Esc" : inDesktop() ? null : "Hold Esc";
  return (
    <ControlCluster
      className="absolute top-(--chrome-inset) right-(--chrome-inset) z-(--z-chrome)"
      data-way-out=""
      onPointerDown={(e) => {
        e.stopPropagation();
      }}
    >
      <ClusterButton
        onClick={() => {
          setImmersiveFrom(store.getState(), false);
        }}
      >
        <Minimize2Icon aria-hidden="true" />
        Leave full screen
        {key === null ? null : <Kbd>{key}</Kbd>}
      </ClusterButton>
    </ControlCluster>
  );
}
