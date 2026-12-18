// SPDX-License-Identifier: MPL-2.0
// The menu's Configuration section: the running phone's options, applied at once or waiting in the restart card at its
// top. A phone started straight from its flash image (the desktop app's `ngfxe-desktop IMAGE`) has no card of its own:
// its image says what it is and which DSP it may run.

import { useCallback, useEffect, useRef, useState } from "react";

import { useApp, useAppStore } from "../../../store/context";
import { cardOf, imageOf, phoneFirmware } from "../../../store/phones";
import { firmwareOf, unbroken } from "../../../model/library/models";
import { type PhoneSession } from "../../../store/store";
import { ConfigForm } from "../../configuration";
import { DeveloperSwitch } from "../../developer";
import { RestartBar } from "../panels/RestartBar";
import { StageControls } from "../stage/StageControls";

/** The running phone's configuration, the identity read-only. With it this browser's own settings: the stage and its
 *  light in *Look and feel* (`../stage/StageControls.tsx`), and at the end *Show developer options*
 *  (`../../developer/DeveloperSwitch.tsx`). */
export function ConfigTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const pending = useApp((s) => s.pending);
  const dsp = useApp((s) => s.dsp);
  const card = useApp((s) => cardOf(s, phone.key));
  // without a card, the image the phone was started from, where its key names one
  const own = useApp((s) => (card ? undefined : imageOf(s, phone.key)));
  const firmware = useApp((s) =>
    card ? phoneFirmware(s, card) : own ? unbroken(firmwareOf(s.support, own.build, own.firmware)) : "",
  );
  const value = { ...phone.options, ...pending.options };
  const waiting = new Set<string>(Object.keys(pending.options));
  if (pending.dsp !== null) waiting.add("dsp");
  const [name, setName] = useState(card?.name ?? "");
  const act = store.getState;
  // the name is kept once typing pauses (and when the tab closes), not per key: each keeping writes the record
  const typed = useRef<{ name: string; timer: ReturnType<typeof setTimeout> } | null>(null);
  const keepName = useCallback(() => {
    const t = typed.current;
    if (!t) return;
    clearTimeout(t.timer);
    typed.current = null;
    if (t.name.trim() !== "") store.getState().renamePhone(phone.key, t.name);
  }, [store, phone.key]);
  useEffect(() => keepName, [keepName]);
  return (
    <div className="flex flex-col gap-4">
      <RestartBar inline />
      <ConfigForm
        mode="running"
        value={value}
        onChange={(p) => {
          act().changeRunning(p);
        }}
        dsp={pending.dsp ?? dsp}
        onDsp={(d) => {
          act().changeRunning({}, d);
        }}
        face={phone.face}
        status={phone.status}
        waiting={waiting}
        name={
          card
            ? {
                value: name,
                onChange: (n) => {
                  setName(n);
                  if (typed.current) clearTimeout(typed.current.timer);
                  typed.current = { name: n, timer: setTimeout(keepName, 700) };
                },
              }
            : undefined
        }
        fixed={
          card
            ? { model: card.model, revision: card.revision, firmware }
            : own
              ? { model: own.model, revision: own.revision, firmware }
              : null
        }
        image={card?.image ?? own?.key ?? null}
        looks={<StageControls />}
        card={
          card?.card_slot === undefined
            ? undefined
            : {
                kind: "kept",
                slot: card.card_slot,
                onChange: () => {
                  act().showCard(phone.key);
                },
              }
        }
      />
      <DeveloperSwitch />
    </div>
  );
}
