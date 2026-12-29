// SPDX-License-Identifier: MPL-2.0
// What comes through the operator needs (an incoming call, a text or multimedia message, a Java app over the air): the
// emulated operator network, said only where the running phone has it off, with the way to Configuration, and the
// phone's telephone, where that is switched off alone, with the way to Actions.

import { Callout } from "@ngfxe/ui-kit/components/form";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { NETWORK } from "../../../model/options/internet";
import { useApp, useAppStore } from "../../../store/context";

/** The network's requirement while the phone runs without it, or with its telephone off. */
export function NetworkNeeded() {
  const store = useAppStore();
  const off = useApp((s) => s.phone !== null && !s.phone.options.network);
  const silent = useApp((s) => s.phone?.status.telephone === false);
  if (!off && !silent) return null;
  const [what, section, title] = off
    ? ([`${NETWORK} is off: turn it on in`, "config", "Configuration"] as const)
    : (["The telephone is off: switch it on in", "actions", "Actions"] as const);
  return (
    <Callout variant="warning" data-network-needed="">
      <span>
        {what}{" "}
        <TextLink asChild tone="action">
          <button
            type="button"
            onClick={() => {
              store.getState().closeDialog();
              store.getState().setMenu(true, section);
            }}
          >
            {title}
          </button>
        </TextLink>
        .
      </span>
    </Callout>
  );
}
