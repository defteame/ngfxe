// SPDX-License-Identifier: MPL-2.0
// Incoming call (the network's command): the caller's number, and what the caller plays once answered (the built-in
// sounds' dial plan, ../../../model/sounds/farEnd.ts). A caller that is no number (`@ngfxe/core`'s `smsSender`, the
// network's rule) is said under the field, and the call waits. It opens during a call too: the second caller waits, or
// hears the busy tone, as the phone's network has it. A phone with its network off gets no call: said at the top.

import { useId, useRef, useState } from "react";

import { smsSender } from "../../../core/sms";
import { farEndWords } from "../../../model/sounds/farEnd";
import { nextCaller } from "../../../model/status/calls";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { useApp, useAppStore } from "../../../store/context";
import { CreditsLink } from "../../credits";
import { usePhoneUi } from "../PhoneUi";
import { NetworkNeeded } from "./NetworkNeeded";
import { useClose } from "./useClose";

export function CallDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "call");
  const close = useClose();
  // until one is typed, a number no call of the phone has: a second caller is told from the first
  const next = useApp((s) => nextCaller(s.phone?.status ?? null));
  const [typed, setTyped] = useState<string | null>(null);
  const from = typed ?? next;
  // the number's field, where the focus starts (a notice of the network above it holds a link)
  const fromField = useRef<HTMLInputElement>(null);
  const id = useId();
  const noNumber = smsSender(from) !== "number";
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      // the number given selected: typing replaces it
      initialFocus={() => {
        fromField.current?.select();
        return fromField.current;
      }}
      title="Incoming call"
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={noNumber}>
            Call the phone
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <NetworkNeeded />
        <form
          id={`${id}-f`}
          onSubmit={(e) => {
            e.preventDefault();
            if (noNumber) return;
            store.getState().phoneCommand({ cmd: "call", from });
            setTyped(null);
            close();
          }}
        >
          <FormFields>
            <FormField
              label="From"
              help={
                noNumber ? undefined : (
                  <>
                    {farEndWords(from)} <CreditsLink />
                  </>
                )
              }
              error={noNumber ? "A number: digits, with + first for an international one" : undefined}
            >
              <Input
                ref={fromField}
                mono
                name="from"
                value={from}
                onChange={(e) => {
                  setTyped(e.target.value);
                }}
              />
            </FormField>
          </FormFields>
        </form>
      </div>
    </Dialog>
  );
}
