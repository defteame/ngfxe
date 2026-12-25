// SPDX-License-Identifier: MPL-2.0
// What comes through the operator needs (an incoming call, a text or multimedia message, a Java app over the air): the
// emulated operator network, said only where the running phone has it off, with the way to Configuration.

import { Callout } from "@ngfxe/ui-kit/components/form";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { NETWORK } from "../../../model/options/internet";
import { useApp, useAppStore } from "../../../store/context";

/** The network's requirement while the phone runs without it. */
export function NetworkNeeded() {
  const store = useAppStore();
  const off = useApp((s) => s.phone !== null && !s.phone.options.network);
  if (!off) return null;
  return (
    <Callout variant="warning" data-network-needed="">
      <span>
        {NETWORK} is off: turn it on in{" "}
        <TextLink asChild tone="action">
          <button
            type="button"
            onClick={() => {
              store.getState().closeDialog();
              store.getState().setMenu(true, "config");
            }}
          >
            Configuration
          </button>
        </TextLink>
        .
      </span>
    </Callout>
  );
}
