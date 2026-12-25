// SPDX-License-Identifier: MPL-2.0
// Incoming text message (the network's commands), of three kinds: a text from a number or a name; a service message, the
// operator's word of a page, which the phone shows with a text or opens by itself; and a cell broadcast, a text on a
// topic. A phone is offered what its software takes: a service message with a browser, a broadcast where its menus have
// a place for them; one with neither gets texts alone, and no choice. Each goes through the emulated network; the dialog
// holds no machine. A text longer than one message goes in several, which the phone joins: the line under it counts
// them, from the second on. What the network would not take (`@ngfxe/core`'s `sms.ts`) is said under its field, and Send
// waits.

import { useId, useState } from "react";

import {
  BROADCAST_TOPIC_MAX,
  noBroadcast,
  noService,
  SMS_NAME_MAX,
  SMS_PARTS_MAX,
  smsCount,
  smsNoSender,
} from "../../../core/sms";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { NetworkNeeded } from "./NetworkNeeded";
import { useClose } from "./useClose";

/** What the message is. */
type Kind = "text" | "service" | "broadcast";

const KINDS: readonly [Kind, string][] = [
  ["text", "Text"],
  ["service", "Service message"],
  ["broadcast", "Cell broadcast"],
];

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
  // where the phone's own menu chooses a broadcast's topics, and whether it shows only what comes after that
  const topicsAt = useApp((s) => s.phone?.face.broadcast_menu);
  const topicFirst = useApp((s) => s.phone?.face.broadcast_topic_first === true);
  const kinds = KINDS.filter(([k]) => (k !== "service" || browser) && (k !== "broadcast" || topicsAt !== undefined));
  const kind = kinds.some(([k]) => k === picked) ? picked : "text";
  const [from, setFrom] = useState("+15550100");
  const [url, setUrl] = useState("http://10.64.0.1/");
  const [arrival, setArrival] = useState<Arrival>("show");
  const [topic, setTopic] = useState("50");
  const [text, setText] = useState("");
  const id = useId();
  const messages = smsCount(text);
  const why = smsNoSender(from);
  // the phone shows no text of a page it opens by itself
  const words = arrival === "show" ? text : "";
  const whyService = noService(url, words);
  const textTooLong = messages > SMS_PARTS_MAX;
  const onTopic = /^ *[0-9]+ *$/.test(topic) ? Number(topic) : Number.NaN;
  const whyBroadcast = noBroadcast(onTopic, text);
  const can = {
    text: why === null && !textTooLong,
    service: whyService === null,
    broadcast: whyBroadcast === null,
  }[kind];
  const long = {
    text: textTooLong ? `Too long: ${String(SMS_PARTS_MAX)} texts at most` : undefined,
    service: whyService === "long" ? "Too long for a service message" : undefined,
    broadcast: whyBroadcast === "long" ? "Too long for a cell broadcast" : undefined,
  }[kind];
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      // the form's first control: a notice of the network above it holds a link, and a number is selected, so that typing
      // replaces it
      initialFocus={() => {
        const form = document.getElementById(`${id}-f`);
        const first = form?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"], [name="from"]') ?? null;
        if (first instanceof HTMLInputElement) first.select();
        return first;
      }}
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
                : kind === "service"
                  ? { cmd: "service", opens: arrival === "open", url, text: words }
                  : { cmd: "broadcast", topic: onTopic, text },
            );
          close();
        }}
      >
        <FormFields>
          <NetworkNeeded />
          {kinds.length > 1 ? (
            <Segmented
              size="field"
              width="field"
              aria-label="Kind"
              value={kind}
              onValueChange={(v) => {
                setPicked(v as Kind);
              }}
            >
              {kinds.map(([k, words]) => (
                <SegmentedItem key={k} value={k}>
                  {words}
                </SegmentedItem>
              ))}
            </Segmented>
          ) : null}
          {kind === "broadcast" ? (
            <FormField
              label="Topic"
              help={`A number from 0 to ${String(BROADCAST_TOPIC_MAX)}. ${topicFirst ? "Turn the topic on in the phone first" : "The phone shows the topics turned on in its own menu"}: ${topicsAt ?? ""}.`}
              error={
                whyBroadcast === "topic" ? `A topic is a number from 0 to ${String(BROADCAST_TOPIC_MAX)}` : undefined
              }
            >
              <Input
                mono
                name="topic"
                inputMode="numeric"
                value={topic}
                onChange={(e) => {
                  setTopic(e.target.value);
                }}
              />
            </FormField>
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
          ) : null}
          {kind === "service" ? (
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
          ) : null}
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
