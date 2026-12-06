// SPDX-License-Identifier: MPL-2.0
// The Pop-Port's one choice, in the configuration and in Actions' Connectors alike: none, the basic headset where the
// phone takes one, or an identified accessory (`../../model/options/plugs.ts`'s mapping onto the options' `headset` and
// `pop_port`). Before a start it sets the options; while the phone runs it plugs in and pulls out, and after an
// identified accessory is pulled out it says the phone notices at its next key press, until it has.

import { RowHelp } from "@ngfxe/ui-kit/components/form-row";
import { NativeSelect, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";

import type { Face, PhoneOptions, PhoneStatus } from "../../core/types";
import { POP_PORT_PULLED, accessoryWords, popPortChoices } from "../../model/options/connectorWords";
import { popPortChoiceOf, popPortNow, popPortOptions } from "../../model/options/plugs";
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
  options: Pick<PhoneOptions, "headset" | "pop_port">;
  now: PhoneStatus | null;
  onSet?: (o: Pick<PhoneOptions, "headset" | "pop_port">) => void;
}) {
  const store = useAppStore();
  const pulled = useApp((s) => now !== null && s.phone?.popPortPulled === true);
  const port = face.connectors.find((c) => c.kind === "pop-port");
  if (port === undefined) return null;
  const choices = popPortChoices(port.options);
  const value = now !== null ? popPortNow(face, now) : popPortChoiceOf(options);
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
      {pulled ? <RowHelp data-pop-port-pulled="">{POP_PORT_PULLED}</RowHelp> : null}
    </>
  );
}
