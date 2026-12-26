// SPDX-License-Identifier: MPL-2.0
// The fields of a special text in *Incoming text message…*: a file, a picture, or a page and its name. A picture is
// drawn in black and white in the page as it is chosen (`./dots.ts`), so the preview is what goes. Whether a file holds
// what its kind takes the core answers, in a notice.

import { useEffect, useId, useState } from "react";

import { Input } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { noService } from "../../../core/sms";
import { PICTURE_MAX } from "../../../model/messages/mms";
import {
  PICTURE_TEXT_MAX,
  SPECIAL_DOTS,
  SPECIAL_FILE,
  SPECIAL_FILE_MAX,
  bookmarkOf,
  noPictureText,
  type SmartKind,
} from "../../../model/messages/special";
import { FileField, useRead } from "./ChosenFile";
import { dotsOf } from "./dots";

export interface SpecialTextProps {
  kind: SmartKind;
  /** Told what goes, as the network takes it: null while something it takes is missing. */
  onContent: (content: string | null) => void;
}

/** The fields of a special text of `kind` (a new one's start empty: a logo has other dots than a picture message). */
export function SpecialText({ kind, onContent }: SpecialTextProps) {
  const id = useId();
  const file = SPECIAL_FILE[kind];
  const dots = SPECIAL_DOTS[kind];
  const [chosen, choose] = useRead(SPECIAL_FILE_MAX, "file", async (f) => ({ text: await f.text() }));
  const [picture, choosePicture] = useRead(PICTURE_MAX, "picture", (f) => dotsOf(f, dots ?? [0, 0]));
  const [under, setUnder] = useState("");
  const [url, setUrl] = useState("http://10.64.0.1/");
  const [name, setName] = useState("");
  const whyUnder = noPictureText(under);
  const content = ((): string | null => {
    if (file) return chosen.kind === "ready" ? chosen.text : null;
    if (!dots) return bookmarkOf(url, name);
    if (picture.kind !== "ready") return null;
    if (kind !== "picture" || under.trim() === "") return picture.digits;
    return whyUnder === null ? `${picture.digits} ${under.trim()}` : null;
  })();
  useEffect(() => {
    onContent(content);
  }, [content, onContent]);
  if (file) {
    return (
      <FileField
        id={`${id}-file`}
        label="File"
        name="file"
        accept={file.accept}
        help={file.is}
        chosen={chosen}
        onChoose={choose}
      />
    );
  }
  if (dots) {
    return (
      <>
        <FileField
          id={`${id}-picture`}
          label="Picture"
          name="picture"
          accept="image/*"
          help={`Sent in black and white, ${String(dots[0])} × ${String(dots[1])} dots.`}
          thumbnail={picture.kind === "ready" ? picture.url : undefined}
          chosen={picture}
          onChoose={choosePicture}
        />
        {kind === "picture" ? (
          <FormField label="Text" optional error={whyUnder === null ? undefined : UNDER_WHY[whyUnder]}>
            <Input
              name="under"
              value={under}
              onChange={(e) => {
                setUnder(e.target.value);
              }}
            />
          </FormField>
        ) : null}
      </>
    );
  }
  return (
    <>
      <FormField
        label="Page"
        error={
          noService(url, "") === "address" ? "An address starts with http:// or https:// and has no spaces" : undefined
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
      <FormField label="Name">
        <Input
          name="name"
          value={name}
          onChange={(e) => {
            setName(e.target.value);
          }}
        />
      </FormField>
    </>
  );
}

/** Why a text can't go under a picture, in words. */
const UNDER_WHY: Record<NonNullable<ReturnType<typeof noPictureText>>, string> = {
  long: `Too long: ${String(PICTURE_TEXT_MAX)} characters at most`,
  letters: "Only Latin letters can go under a picture",
};
