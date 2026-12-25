// SPDX-License-Identifier: MPL-2.0
// *Incoming multimedia message…*: a sender, subject, text, picture, and a sound or a video, sent through the emulated
// operator's MMSC (`mms_in`; the core answers in a notice). The picture is fitted in the page as it is chosen
// (`./mmsPicture.ts`), so the preview is what goes; a sound or a video goes as it is. Send waits for one of them. With
// the network on, the line under the title says what the phone needs to fetch it (`MMS_SETTINGS_NOTE`).

import { useId, useRef, useState } from "react";

import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { FilePick } from "@ngfxe/ui-kit/components/file-pick";
import { Input, Spinner, Textarea } from "@ngfxe/ui-kit/components/form";
import { FormField, FormFields } from "@ngfxe/ui-kit/components/form-field";
import { errorText } from "../../../shared/lib/text";
import { useApp, useAppStore } from "../../../store/context";
import { pictureOf, type Fitted } from "./mmsPicture";
import { usePhoneUi } from "../PhoneUi";
import {
  CLIP_ACCEPT,
  MMS_FROM,
  MMS_SETTINGS_NOTE,
  PICTURE_MAX,
  canSendMms,
  filesOver,
} from "../../../model/messages/mms";
import { FileField, useChosen } from "./ChosenFile";
import { NetworkNeeded } from "./NetworkNeeded";

/** The picture chosen: none, being fitted, fitted (what goes), or not to be had (why, in words). */
export type Picture =
  | { kind: "none" }
  | { kind: "reading"; name: string; size: number }
  | { kind: "ready"; name: string; fitted: Fitted }
  | { kind: "failed"; name: string; size: number; why: string };

export function MmsDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "mms");
  // with the network on, what the phone needs to fetch the message (without it, `NetworkNeeded` says so)
  const network = useApp((s) => s.phone?.options.network === true);
  const close = () => {
    store.getState().closeDialog();
  };
  const [from, setFrom] = useState(MMS_FROM);
  const [subject, setSubject] = useState("");
  const [text, setText] = useState("");
  const [picture, setPicture] = useState<Picture>({ kind: "none" });
  const [clip, chooseClip] = useChosen(PICTURE_MAX, "file");
  // the last choice's number: a picture fitted after another was chosen is let go
  const turn = useRef(0);
  // the form's first field, where the focus starts (a notice of the network above it holds a link)
  const fromField = useRef<HTMLInputElement>(null);
  const id = useId();
  const choose = (f: File | undefined) => {
    const n = ++turn.current;
    if (f === undefined) {
      setPicture({ kind: "none" });
      return;
    }
    setPicture({ kind: "reading", name: f.name, size: f.size });
    pictureOf(f).then(
      (fitted) => {
        if (n === turn.current) setPicture({ kind: "ready", name: f.name, fitted });
      },
      (e: unknown) => {
        if (n === turn.current) setPicture({ kind: "failed", name: f.name, size: f.size, why: errorText(e) });
      },
    );
  };
  const over = filesOver(picture.kind === "ready" ? picture.fitted.octets : 0, clip.kind === "ready" ? clip.size : 0);
  const can = canSendMms(text, picture.kind, clip.kind) && over === undefined;
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusStage}
      // the number given selected, as SMS and Call have it: typing replaces it
      initialFocus={() => {
        fromField.current?.select();
        return fromField.current;
      }}
      title="Incoming multimedia message"
      {...(network ? { description: MMS_SETTINGS_NOTE } : {})}
      footerStart={
        can || picture.kind !== "none" || clip.kind !== "none" ? undefined : "Add a text, a picture, a sound or a video"
      }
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
        <form
          id={`${id}-f`}
          onSubmit={(e) => {
            e.preventDefault();
            if (!can) return;
            store.getState().phoneCommand({
              cmd: "mms_in",
              from,
              subject,
              text,
              picture: picture.kind === "ready" ? picture.fitted.url : null,
              clips: clip.kind === "ready" ? [{ name: clip.name, url: clip.url }] : [],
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
            <FormField
              label="Picture"
              optional
              help={pictureHelp(picture)}
              error={picture.kind === "failed" ? picture.why : undefined}
            >
              <FilePick
                name="picture"
                accept="image/*"
                file={pictureFile(picture)}
                {...(picture.kind === "ready" ? { thumbnail: picture.fitted.url } : {})}
                onPick={choose}
                onRemove={() => {
                  choose(undefined);
                }}
              />
            </FormField>
            <FileField
              id={`${id}-clip`}
              label="Sound or video"
              name="clip"
              accept={CLIP_ACCEPT}
              optional
              chosen={clip}
              problem={over}
              onChoose={chooseClip}
            />
          </FormFields>
        </form>
      </div>
    </Dialog>
  );
}

/** The picture as the pick shows it: the file being fitted or refused, or what goes (its name, the fitted size). */
function pictureFile(picture: Picture): { name: string; size: number } | null {
  switch (picture.kind) {
    case "reading":
    case "failed":
      return { name: picture.name, size: picture.size };
    case "ready":
      return { name: picture.name, size: picture.fitted.octets };
    default:
      return null;
  }
}

/** The line under the picture: being made smaller, or how it goes. */
function pictureHelp(picture: Picture) {
  switch (picture.kind) {
    case "reading":
      return (
        <span className="inline-flex items-center gap-2">
          <Spinner size="note" /> Resizing…
        </span>
      );
    case "ready":
      return `Sent as a ${String(picture.fitted.width)} × ${String(picture.fitted.height)} JPEG.`;
    default:
      return undefined;
  }
}
