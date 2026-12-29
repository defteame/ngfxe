// SPDX-License-Identifier: MPL-2.0
// Incoming message (the network's commands): a text from a number or a name; a service message, the operator's word
// of a page, which the phone shows with a text or opens by itself; a cell broadcast, a text on a topic; a flash message,
// a text the phone shows as it comes; a position request, which the phone asks its user about; and the special texts,
// which the phone takes for what they hold: a business card, a calendar entry, a tone, a logo, a picture, a bookmark
// (`./SpecialText.tsx`). A phone is offered what its software takes: a service message with a browser, a broadcast where
// its menus have a place for them, a flash message where it shows one, a position request unless the phone told the
// network it takes none (Send waits until it told), the special texts its description names; one with none of them
// gets texts alone, and no choice. Each goes through the emulated network; the dialog holds no machine. A text longer
// than one message goes in several, which the phone joins: the line under it counts them, from the second on. What the
// network would not take (`@ngfxe/core`'s `sms.ts`) is said under its field, and Send waits.

import { Suspense, useId, useState } from "react";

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
import { NativeSelect, NativeSelectOptGroup, NativeSelectOption } from "@ngfxe/ui-kit/components/native-select";
import { Segmented, SegmentedItem } from "@ngfxe/ui-kit/components/segmented";
import { SPECIAL, type SmartKind } from "../../../model/messages/special";
import { netOf } from "../../../model/status/status";
import { useApp, useAppStore } from "../../../store/context";
import { chunk } from "../../chrome";
import { usePhoneUi } from "../PhoneUi";
import { NetworkNeeded } from "./NetworkNeeded";
import type { SpecialTextProps } from "./SpecialText";
import { useClose } from "./useClose";

/** The special texts' fields: their own chunk (they read files and draw pictures), loaded the first time one is chosen. */
const SpecialText = chunk<SpecialTextProps>(() => import("./SpecialText").then((m) => m.SpecialText));

/** What the message is. */
type Kind = "text" | "flash" | "service" | "broadcast" | "position" | SmartKind;

const KINDS: readonly [Exclude<Kind, SmartKind>, string][] = [
  ["text", "Text message"],
  ["flash", "Flash message"],
  ["service", "Service message"],
  ["broadcast", "Cell broadcast"],
  ["position", "Position request"],
];

/** A phone that takes no special text. */
const NONE: readonly SmartKind[] = [];

/** What the network does with a position request nobody answers on the phone. */
type Unanswered = "refuse" | "allow";

/** What a service message does when it comes. */
type Arrival = "show" | "open";

/** What a service message is, said under its page. */
const SERVICE_IS: Record<Arrival, string> = {
  show: "A link from the operator. The phone offers to open the page.",
  open: "A link from the operator. The phone opens the page by itself if its settings allow it.",
};

/** Why no position request can go: for now (`wait`), off the network or before the phone told whether it `takes` one, or
 *  ever (`never`), once it told that it takes none. */
function noPosition(onNetwork: boolean, takes: boolean | null): { wait?: string; never?: string } | null {
  if (!onNetwork) return { wait: "The phone is not on the network yet" };
  if (takes === null)
    return { wait: "The phone hasn't said yet whether it takes a request: send it a text message first" };
  return takes ? null : { never: "This phone's software takes no position requests" };
}

/** What is said under the text: how many messages it goes in from the second on, else what a flash message is. A text
 *  that is too long says so itself. */
function helpOf(kind: "text" | "flash" | "service" | "broadcast", messages: number): string | undefined {
  if (kind !== "text" && kind !== "flash") return undefined;
  if (messages > SMS_PARTS_MAX) return undefined;
  if (messages > 1) return `${String(messages)} texts`;
  return kind === "flash" ? "The phone shows it as soon as it comes." : undefined;
}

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
  const shut = useClose();
  // a position request chosen before the phone told: it stays chosen in this window, with what the phone then told
  const [waited, setWaited] = useState(false);
  // a service message's page opens in the phone's browser
  const browser = useApp((s) => s.phone?.face.abilities.browser === true);
  const [picked, setPicked] = useState<Kind>("text");
  // where the phone's own menu chooses a broadcast's topics, and whether it shows only what comes after that
  const topicsAt = useApp((s) => s.phone?.face.broadcast_menu);
  const topicFirst = useApp((s) => s.phone?.face.broadcast_topic_first === true);
  const flashes = useApp((s) => s.phone?.face.flash_texts === true);
  // whether the phone's software takes a position request, as the phone told the network; null until it told
  const positions = useApp((s) => (s.phone === null ? false : s.phone.status.takes_positions));
  const onNetwork = useApp((s) => s.phone !== null && netOf(s.phone.status) === "registered");
  // the next window starts with a position request only where the phone takes one
  const close = () => {
    setWaited(false);
    if (picked === "position" && positions !== true) setPicked("text");
    shut();
  };
  const offered = {
    text: true,
    flash: flashes,
    service: browser,
    broadcast: topicsAt !== undefined,
    position: positions !== false || waited,
  };
  const kinds = KINDS.filter(([k]) => offered[k]);
  const specials = useApp((s) => s.phone?.face.special_texts) ?? NONE;
  const smart = specials.find((k) => k === picked) ?? null;
  const kind = smart === null ? (kinds.find(([k]) => k === picked)?.[0] ?? "text") : "special";
  const whyPosition = kind === "position" ? noPosition(onNetwork, positions) : null;
  // what the special text's fields hold; null while something it takes is missing
  const [content, setContent] = useState<string | null>(null);
  const [from, setFrom] = useState("+15550100");
  const [url, setUrl] = useState("http://10.64.0.1/");
  const [arrival, setArrival] = useState<Arrival>("show");
  const [topic, setTopic] = useState("50");
  const [unanswered, setUnanswered] = useState<Unanswered>("refuse");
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
    flash: why === null && !textTooLong,
    service: whyService === null,
    broadcast: whyBroadcast === null,
    position: why === null && whyPosition === null,
    special: why === null && content !== null,
  }[kind];
  const longText = textTooLong ? `Too long: ${String(SMS_PARTS_MAX)} texts at most` : undefined;
  const long = {
    text: longText,
    flash: longText,
    service: whyService === "long" ? "Too long for a service message" : undefined,
    broadcast: whyBroadcast === "long" ? "Too long for a cell broadcast" : undefined,
    position: undefined,
    special: undefined,
  }[kind];
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusBack}
      // the form's first control: a notice of the network above it holds a link, and a number is selected, so that typing
      // replaces it
      initialFocus={() => {
        const form = document.getElementById(`${id}-f`);
        const first = form?.querySelector<HTMLElement>('select[name="kind"], [name="from"]') ?? null;
        if (first instanceof HTMLInputElement) first.select();
        return first;
      }}
      title="Incoming message"
      grows="form"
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
          const app = store.getState();
          if (smart !== null) app.phoneCommand({ cmd: "smart", from, kind: smart, content: content ?? "" });
          else if (kind === "service")
            app.phoneCommand({ cmd: "service", opens: arrival === "open", url, text: words });
          else if (kind === "broadcast") app.phoneCommand({ cmd: "broadcast", topic: onTopic, text });
          else if (kind === "position") app.phoneCommand({ cmd: "position", from, allows: unanswered === "allow" });
          else
            app.phoneCommand(kind === "flash" ? { cmd: "sms", from, text, flash: true } : { cmd: "sms", from, text });
          close();
        }}
      >
        <FormFields>
          <NetworkNeeded />
          {kinds.length + specials.length > 1 ? (
            // a wait is said as help, not as a mistake
            <FormField label="Kind" help={whyPosition?.wait} error={whyPosition?.never}>
              <NativeSelect
                name="kind"
                width="field"
                value={smart ?? kind}
                onChange={(e) => {
                  setPicked(e.target.value as Kind);
                  setWaited(e.target.value === "position" && positions === null);
                  setContent(null);
                }}
              >
                {kinds.map(([k, words]) => (
                  <NativeSelectOption key={k} value={k}>
                    {words}
                  </NativeSelectOption>
                ))}
                {specials.length > 0 ? (
                  <NativeSelectOptGroup label="Special texts">
                    {specials.map((k) => (
                      <NativeSelectOption key={k} value={k}>
                        {SPECIAL[k]}
                      </NativeSelectOption>
                    ))}
                  </NativeSelectOptGroup>
                ) : null}
              </NativeSelect>
            </FormField>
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
          {kind === "text" || kind === "flash" || kind === "special" || kind === "position" ? (
            <FormField
              label="From"
              help={kind === "position" ? "Who asks where the phone is. You accept or refuse on the phone." : undefined}
              error={why !== null ? senderWords(why) : undefined}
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
          ) : null}
          {kind === "position" ? (
            <FormField label="If nobody answers">
              <Segmented
                size="field"
                width="field"
                value={unanswered}
                onValueChange={(v) => {
                  setUnanswered(v as Unanswered);
                }}
              >
                <SegmentedItem value="refuse">Refused</SegmentedItem>
                <SegmentedItem value="allow">Allowed</SegmentedItem>
              </Segmented>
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
          {smart !== null ? (
            <Suspense fallback={null}>
              <SpecialText key={smart} kind={smart} onContent={setContent} />
            </Suspense>
          ) : null}
          {kind === "special" || kind === "position" || (kind === "service" && arrival === "open") ? null : (
            <FormField label="Text" help={helpOf(kind, messages)} error={long}>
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
