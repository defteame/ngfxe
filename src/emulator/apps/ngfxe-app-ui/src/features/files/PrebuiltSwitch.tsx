// SPDX-License-Identifier: MPL-2.0
// *Export all content…*'s switch for what came with the phone, or that this phone's can't be told apart.

import { ToggleRow } from "@ngfxe/ui-kit/components/form-row";

import { PREBUILT_SWITCH, PREBUILT_UNKNOWN } from "../../model/files/words";

export function PrebuiltSwitch({
  known,
  on,
  onChange,
}: {
  known: boolean;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  if (!known)
    return (
      <p className="text-note text-muted-foreground" data-prebuilt="unknown">
        {PREBUILT_UNKNOWN}
      </p>
    );
  return (
    <ToggleRow checked={on} data-prebuilt={on ? "on" : "off"} onCheckedChange={onChange}>
      {PREBUILT_SWITCH}
    </ToggleRow>
  );
}
