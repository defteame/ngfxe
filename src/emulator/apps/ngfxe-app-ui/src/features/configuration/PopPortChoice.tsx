// SPDX-License-Identifier: MPL-2.0
// The Pop-Port's one choice, in the configuration and in Actions' Connectors alike: none, the basic headset or the USB
// cable where the phone takes one, or an identified accessory (`../../model/options/plugs.ts`'s mapping onto the
// options' `headset`, `usb_cable` and `pop_port`). Before a start it sets the options; while the phone runs it plugs in
// and pulls out, and shows what was chosen while the one before is on its way out.

import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { Face } from "../../core/types";
import { accessoryWords, popPortChoices } from "../../model/options/connectorWords";
import { type PopPortOptions, popPortChoiceOf, popPortNow, popPortOptions } from "../../model/options/plugs";
import type { SteadyStatus } from "../../model/status/pulse";
import { useApp, useAppStore } from "../../store/context";

/** The Pop-Port's choice; `now`: the running phone's status (its choice plugs and pulls), else `onSet` takes the
 *  options; `name`: the field's (the configuration's option, else a place's own). Nothing where the face has no
 *  Pop-Port. */
export function PopPortChoice({
  id,
  name = "pop_port",
  face,
  options,
  now,
  onSet,
}: {
  id: string;
  name?: string;
  face: Face;
  options: PopPortOptions;
  now: SteadyStatus | null;
  onSet?: (o: PopPortOptions) => void;
}) {
  const store = useAppStore();
  const next = useApp((s) => (now !== null ? (s.phone?.popPortNext?.accessory ?? null) : null));
  const port = face.connectors.find((c) => c.kind === "pop-port");
  if (port === undefined) return null;
  const choices = popPortChoices(port.options);
  const value = now !== null ? (next ?? popPortNow(face, now)) : popPortChoiceOf(options);
  const chosen = port.options.find((a) => a.identified && a.id === value);
  return (
    <>
      <NativeSelect
        id={id}
        name={name}
        data-option={name}
        width="field"
        value={choices.some((c) => c.value === value) ? value : ""}
        onChange={(e) => {
          const v = e.target.value;
          if (now !== null) store.getState().choosePopPort(v);
          else onSet?.(popPortOptions(v));
        }}
      >
        {choices.map((c) => (
          <NativeSelectOption key={c.value} value={c.value}>
            {c.label}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      {/* what the identified one in it is, in a few words */}
      {chosen === undefined ? null : (
        <p className="text-note text-muted-foreground" data-accessory-words="">
          {accessoryWords(chosen.id, chosen.title)}
        </p>
      )}
    </>
  );
}
