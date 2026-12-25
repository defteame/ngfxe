// SPDX-License-Identifier: MPL-2.0
// *Incoming e-mail…*: a sender, subject, text and a file, put into the phone's mailbox at the emulated operator's mail
// service (`mail_in`; the core answers in a notice). Send waits for a subject, a text or a file. The line under the
// title says when the phone shows it, and what the phone needs to fetch it: the operator's e-mail settings, sent from
// here where the phone takes them, else shown to be typed into its own form.

import { CopyIcon } from "lucide-react";
import { useId, useRef, useState } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { useApp, useAppStore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import {
  canSendMail,
  MAILBOX,
  MAILBOX_TEXT,
  MAIL_FILES_MAX,
  MAIL_FROM,
  MAIL_SETTINGS_IF,
  MAIL_SETTINGS_SEND,
  MAIL_SETTINGS_TYPE,
  MAIL_WAITS,
} from "../../../model/messages/mail";
import { FileField, useChosen } from "./ChosenFile";
import { NetworkNeeded } from "./NetworkNeeded";

/** The phone's mailbox to be typed into a phone that takes no settings for it, and a button that copies it. */
function MailboxToType() {
  const store = useAppStore();
  return (
    <div className="flex flex-col gap-2 rounded-md bg-tint px-3 py-2.5" data-mailbox="">
      <p className="text-body">{MAIL_SETTINGS_TYPE}</p>
      <KeyValueList>
        {MAILBOX.map((f) => (
          <KeyValue key={f.label} label={f.label} mono>
            {f.value}
          </KeyValue>
        ))}
      </KeyValueList>
      <Button
        type="button"
        size="sm"
        variant="outline"
        className="self-start"
        onClick={() => {
          store.getState().copyText(MAILBOX_TEXT, "E-mail settings");
        }}
      >
        <CopyIcon /> Copy
      </Button>
    </div>
  );
}

export function MailDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "mail");
  // with the network on, what the phone needs to fetch it (without it, `NetworkNeeded` says so)
  const network = useApp((s) => s.phone?.options.network === true);
  const program = useApp((s) => s.phone?.face.abilities.mail ?? "no");
  const close = () => {
    store.getState().closeDialog();
  };
  const [from, setFrom] = useState(MAIL_FROM);
  const [subject, setSubject] = useState("");
  const [text, setText] = useState("");
  const [file, chooseFile] = useChosen(MAIL_FILES_MAX, "file");
  // the form's first field, where the focus starts (the line above it holds a link)
  const fromField = useRef<HTMLInputElement>(null);
  const id = useId();
  const can = canSendMail(subject, text, file.kind);
  const waits =
    program === "sent" ? (
      <>
        {MAIL_WAITS} {MAIL_SETTINGS_IF}{" "}
        <TextLink asChild tone="action">
          <button
            type="button"
            onClick={() => {
              store.getState().phoneCommand({ cmd: "settings", what: "mail" });
            }}
          >
            {MAIL_SETTINGS_SEND}
          </button>
        </TextLink>
        .
      </>
    ) : (
      MAIL_WAITS
    );
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      // the sender given selected, as the other messages' dialogs have it: typing replaces it
      initialFocus={() => {
        fromField.current?.select();
        return fromField.current;
      }}
      title="Incoming e-mail"
      {...(network ? { description: waits } : {})}
      footerStart={can || file.kind !== "none" ? undefined : "Add a subject, a text or a file"}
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
      <div className="flex flex-col gap-4">
        <NetworkNeeded />
        {network && program === "typed" ? <MailboxToType /> : null}
        <form
          id={`${id}-f`}
          onSubmit={(e) => {
            e.preventDefault();
            if (!can) return;
            store.getState().phoneCommand({
              cmd: "mail_in",
              from,
              subject,
              text,
              files: file.kind === "ready" ? [{ name: file.name, data_url: file.url }] : [],
            });
            close();
          }}
        >
          <FormFields>
            <FormField label="From">
              <Input
                ref={fromField}
                mono
                name="from"
                value={from}
                onChange={(e) => {
                  setFrom(e.target.value);
                }}
              />
            </FormField>
            <FormField label="Subject" optional>
              <Input
                name="subject"
                value={subject}
                onChange={(e) => {
                  setSubject(e.target.value);
                }}
              />
            </FormField>
            <FormField label="Text">
              <Textarea
                name="text"
                rows={3}
                className="resize-y"
                value={text}
                onChange={(e) => {
                  setText(e.target.value);
                }}
              />
            </FormField>
            <FileField
              id={`${id}-file`}
              label="File"
              optional
              name="file"
              accept="*/*"
              chosen={file}
              onChoose={chooseFile}
            />
          </FormFields>
        </form>
      </div>
    </Dialog>
  );
}
