// SPDX-License-Identifier: MPL-2.0
// A file a dialog sends the phone: its chooser and its field. As it is, it goes as a `data:` URL on the page's protocol;
// one the page reads first, as what was read.

import { useRef, useState } from "react";

import { FilePick } from "@ngfxe/ui-kit/components/file-pick";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { formatSize } from "@ngfxe/ui-kit/format";
import { dataUrlOf } from "../../../shared/lib/dataUrl";
import { errorText } from "../../../shared/lib/text";

/** A chosen file: none, being read, read (what it holds), or refused (why). */
export type Read<T> =
  | { kind: "none" }
  | { kind: "reading"; name: string; size: number }
  | ({ kind: "ready"; name: string; size: number } & T)
  | { kind: "failed"; name: string; size: number; why: string };

/** A chosen file as it is: its `data:` URL. */
export type Chosen = Read<{ url: string }>;

/** A file's field: the file chosen, why it cannot go (its own reason first, then `problem`). */
export function FileField({
  id,
  label,
  name,
  accept,
  optional = false,
  chosen,
  problem,
  thumbnail,
  help,
  onChoose,
}: {
  id: string;
  label: string;
  name: string;
  accept: string;
  optional?: boolean;
  chosen: Read<object>;
  problem?: string | undefined;
  /** A picture's address, drawn before its name. */
  thumbnail?: string | undefined;
  /** The line under the field. */
  help?: string | undefined;
  onChoose: (f: File | undefined) => void;
}) {
  return (
    <FormField
      id={id}
      label={label}
      optional={optional}
      help={
        chosen.kind === "reading" ? (
          <span className="inline-flex items-center gap-2">
            <Spinner size="note" /> Reading…
          </span>
        ) : (
          help
        )
      }
      error={chosen.kind === "failed" ? chosen.why : problem}
    >
      <FilePick
        name={name}
        accept={accept}
        file={chosen.kind === "none" ? null : { name: chosen.name, size: chosen.size }}
        {...(thumbnail === undefined ? {} : { thumbnail })}
        onPick={onChoose}
        onRemove={() => {
          onChoose(undefined);
        }}
      />
    </FormField>
  );
}

/** A file's chooser: read once chosen, refused past `max` bytes; a file read after another was chosen is dropped. */
export function useChosen(max: number, what: string): [Chosen, (f: File | undefined) => void] {
  return useRead(max, what, async (f) => ({ url: await dataUrlOf(f) }));
}

/** `useChosen` for a file the page reads itself: `read` answers what it holds, or rejects with why, in words. */
export function useRead<T extends object>(
  max: number,
  what: string,
  read: (f: File) => Promise<T>,
): [Read<T>, (f: File | undefined) => void] {
  const [chosen, setChosen] = useState<Read<T>>({ kind: "none" });
  const turn = useRef(0);
  const choose = (f: File | undefined) => {
    const n = ++turn.current;
    if (f === undefined) {
      setChosen({ kind: "none" });
      return;
    }
    if (f.size > max) {
      setChosen({ kind: "failed", name: f.name, size: f.size, why: `The ${what} is larger than ${formatSize(max)}` });
      return;
    }
    setChosen({ kind: "reading", name: f.name, size: f.size });
    read(f).then(
      (held) => {
        if (n === turn.current) setChosen({ ...held, kind: "ready", name: f.name, size: f.size });
      },
      (e: unknown) => {
        if (n === turn.current) setChosen({ kind: "failed", name: f.name, size: f.size, why: errorText(e) });
      },
    );
  };
  return [chosen, choose];
}
