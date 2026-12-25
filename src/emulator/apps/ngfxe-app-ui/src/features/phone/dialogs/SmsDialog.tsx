// SPDX-License-Identifier: MPL-2.0
// Incoming text message (the network's commands), of two kinds: a text from a number or a name, and a service message,
// the operator's word of a page, which the phone shows with a text or opens by itself. A phone without a browser gets
// texts alone, and no choice. Each goes through the emulated network; the dialog holds no machine. A text longer than
// one message goes in several, which the phone joins: the line under it counts them, from the second on. What the
// network would not take (`@ngfxe/core`'s `sms.ts`) is said under its field, and Send waits.

import { useId, useState } from "react";

import { noService, SMS_NAME_MAX, SMS_PARTS_MAX, smsCount, smsNoSender } from "../../../core/sms";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { useClose } from "./useClose";

/** What the message is. */
type Kind = "text" | "service";

/** What a service message does when it comes. */
type Arrival = "show" | "open";

/** What a service message is, said under its page. */
const SERVICE_IS: Record<Arrival, string> = {
  show: "A link from the operator. The phone offers to open the page.",
  open: "A link from the operator. The phone opens the page by itself if its settings allow it.",
};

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
  // a service message's page opens in the phone's browser
  const browser = useApp((s) => s.phone?.face.abilities.browser === true);
  const [picked, setPicked] = useState<Kind>("text");
  const kind = browser ? picked : "text";
  const [from, setFrom] = useState("+15550100");
  const [url, setUrl] = useState("http://10.64.0.1/");
  const [arrival, setArrival] = useState<Arrival>("show");
  const [text, setText] = useState("");
  const id = useId();
  const messages = smsCount(text);
  const why = smsNoSender(from);
  // the phone shows no text of a page it opens by itself
  const words = arrival === "show" ? text : "";
  const whyService = noService(url, words);
  const textTooLong = messages > SMS_PARTS_MAX;
  const can = kind === "text" ? why === null && !textTooLong : whyService === null;
  const long = {
    text: textTooLong ? `Too long: ${String(SMS_PARTS_MAX)} texts at most` : undefined,
    service: whyService === "long" ? "Too long for a service message" : undefined,
  }[kind];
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
          <Button type="submit" form={`${id}-f`} disabled={!can}>
            Send
          </Button>
        </>
      }
    >
      <form
        id={`${id}-f`}
        onSubmit={(e) => {
          e.preventDefault();
          if (!can) return;
          store
            .getState()
            .phoneCommand(
              kind === "text"
                ? { cmd: "sms", from, text }
                : { cmd: "service", opens: arrival === "open", url, text: words },
            );
          close();
        }}
      >
        <FormFields>
          {browser ? (
            <Segmented
              size="field"
              width="field"
              aria-label="Kind"
              value={kind}
              onValueChange={(v) => {
                setPicked(v as Kind);
              }}
            >
              <SegmentedItem value="text">Text</SegmentedItem>
              <SegmentedItem value="service">Service message</SegmentedItem>
            </Segmented>
          ) : null}
          {kind === "text" ? (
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
          ) : (
            <>
              <FormField
                label="Page"
                help={SERVICE_IS[arrival]}
                error={
                  whyService === "address" ? "An address starts with http:// or https:// and has no spaces" : undefined
                }
              >
                <Input
                  mono
                  name="url"
                  inputMode="url"
                  value={url}
                  onChange={(e) => {
                    setUrl(e.target.value);
                  }}
                />
              </FormField>
              <FormField label="On arrival">
                <Segmented
                  size="field"
                  width="field"
                  value={arrival}
                  onValueChange={(v) => {
                    setArrival(v as Arrival);
                  }}
                >
                  <SegmentedItem value="show">Show a message</SegmentedItem>
                  <SegmentedItem value="open">Open the page</SegmentedItem>
                </Segmented>
              </FormField>
            </>
          )}
          {kind === "service" && arrival === "open" ? null : (
            <FormField
              label="Text"
              help={kind === "text" && messages > 1 && !textTooLong ? `${String(messages)} texts` : undefined}
              error={long}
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
          )}
        </FormFields>
      </form>
    </Dialog>
  );
}
