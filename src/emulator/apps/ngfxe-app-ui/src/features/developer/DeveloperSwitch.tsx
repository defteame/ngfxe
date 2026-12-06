// SPDX-License-Identifier: MPL-2.0
// The developer options: one setting, *Show developer options* (a switch at the end of the running phone's
// Configuration section, and a palette command), kept per browser (`ngfxe.developer`), off unless chosen. What it shows
// is a menu section of its own, the last, after Logs (`../phone/registry/sections.ts`), present only while the switch
// is on (off: no header, icon, command or tab stop). Every developer-only control uses one mechanism: `useDeveloper()`
// says whether they are shown, and a `DeveloperGroup` renders its controls only then. A developer control's setting
// applies only while the options are shown (the store's `ditherInUse`).
//
// Turning it on shows the section and opens nothing (the line under the switch says where to look); turning it off
// while that section is open closes it (`setDeveloper`).
//
// It is no boundary and hides nothing for secrecy: the controls are for developing the emulator's own look, ship in the
// page's code either way, and anyone may turn them on.

import { Separator } from "@ngfxe/ui-kit/components/form";
import { ToggleRow } from "@ngfxe/ui-kit/components/form-row";
import { useAppStore } from "../../store/context";
import { useDeveloper } from "./useDeveloper";

/** *Show developer options*: the switch after a hairline, where to find what it shows said under it. */
export function DeveloperSwitch() {
  const store = useAppStore();
  const on = useDeveloper();
  return (
    <div className="flex flex-col gap-4" data-developer-switch="">
      <Separator />
      <ToggleRow
        checked={on}
        note="Adds a Developer section to the menu."
        noteData={{ "data-developer-line": "" }}
        onCheckedChange={(v) => {
          store.getState().setDeveloper(v);
        }}
      >
        Show developer options
      </ToggleRow>
    </div>
  );
}
