// SPDX-License-Identifier: MPL-2.0
// Incoming call (the network's command): the caller's number, and what the caller plays once answered (the built-in
// sounds' dial plan, ../../../model/sounds/farEnd.ts).

import { useId, useState } from "react";

import { farEndWords } from "../../../model/sounds/farEnd";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { useApp, useAppStore } from "../../../store/context";
import { CreditsLink } from "../../credits";
import { usePhoneUi } from "../PhoneUi";
import { useClose } from "./useClose";

export function CallDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "call");
  const close = useClose();
  const [from, setFrom] = useState("+15550123");
  const id = useId();
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      title="Incoming call"
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`}>
            Call the phone
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          store.getState().phoneCommand({ cmd: "call", from });
          close();
        }}
      >
        <FormFields>
          <FormField
            label="From"
            help={
              <>
                {farEndWords(from)} <CreditsLink />
              </>
            }
          >
            <Input
              mono
              name="from"
              value={from}
              onChange={(e) => {
                setFrom(e.target.value);
              }}
            />
          </FormField>
        </FormFields>
      </form>
    </Dialog>
  );
}
