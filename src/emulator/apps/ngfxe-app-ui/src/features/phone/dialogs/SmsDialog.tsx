// SPDX-License-Identifier: MPL-2.0
// Incoming text message (the network's command): its sender and text, sent through the emulated network; the dialog
// holds no machine. A text longer than one message goes in several, which the phone joins: the line under it counts
// them, from the second on. What the network would not take (`@ngfxe/core`'s `sms.ts`) is said under its field, and
// Send waits.

import { useId, useState } from "react";

import { SMS_NAME_MAX, SMS_PARTS_MAX, smsCount, smsNoSender } from "../../../core/sms";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { useClose } from "./useClose";

/** Why the sender can't be, in words: the character a name can't hold, its length, or what a sender is. */
function senderWords(why: NonNullable<ReturnType<typeof smsNoSender>>): string {
  if ("char" in why) return `“${why.char}” can't be in a sender's name`;
  if ("long" in why) return `A sender's name is ${String(SMS_NAME_MAX)} characters at most`;
  return `A number, or a name of up to ${String(SMS_NAME_MAX)} characters`;
}

export function SmsDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "sms");
  const close = useClose();
  const [from, setFrom] = useState("+15550100");
  const [text, setText] = useState("");
  const id = useId();
  const messages = smsCount(text);
  const tooLong = messages > SMS_PARTS_MAX;
  const why = smsNoSender(from);
  const noSender = why !== null;
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      title="Incoming text message"
      grows
      footer={
        <>
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" form={`${id}-f`} disabled={tooLong || noSender}>
            Send
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          if (tooLong || noSender) return;
          store.getState().phoneCommand({ cmd: "sms", from, text });
          close();
        }}
      >
        <FormFields>
          <FormField label="From" error={why === null ? undefined : senderWords(why)}>
            <Input
              mono
              name="from"
              value={from}
              onChange={(e) => {
                setFrom(e.target.value);
              }}
            />
          </FormField>
          <FormField
            label="Text"
            help={messages > 1 && !tooLong ? `${String(messages)} texts` : undefined}
            error={tooLong ? `Too long: ${String(SMS_PARTS_MAX)} texts at most` : undefined}
          >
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
