// SPDX-License-Identifier: MPL-2.0
// Incoming text message (the network's command): its sender and text, sent through the emulated network; the dialog
// holds no machine.

import { useId, useState } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { useClose } from "./useClose";

export function SmsDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "sms");
  const close = useClose();
  const [from, setFrom] = useState("+15550100");
  const [text, setText] = useState("");
  const id = useId();
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      title="Incoming text message"
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`}>
            Send
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          store.getState().phoneCommand({ cmd: "sms", from, text });
          close();
        }}
      >
        <FormFields>
          <FormField label="From">
            <Input
              mono
              name="from"
              value={from}
              onChange={(e) => {
                setFrom(e.target.value);
              }}
            />
          </FormField>
          <FormField label="Text">
            <Textarea
              name="text"
              rows={4}
              className="resize-y"
              value={text}
              onChange={(e) => {
                setText(e.target.value);
              }}
            />
          </FormField>
        </FormFields>
      </form>
    </Dialog>
  );
}
