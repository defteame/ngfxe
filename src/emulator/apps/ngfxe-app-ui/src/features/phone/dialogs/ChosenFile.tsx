// SPDX-License-Identifier: MPL-2.0
// A file a dialog sends the phone as it is, a `data:` URL on the page's protocol: its chooser and its field.

import { useRef, useState } from "react";

import { FilePick } from "@ngfxe/ui-kit/components/file-pick";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { FormField } from "@ngfxe/ui-kit/components/form-field";
import { formatSize } from "@ngfxe/ui-kit/format";
import { dataUrlOf } from "../../../shared/lib/dataUrl";
import { errorText } from "../../../shared/lib/text";

/** A chosen file: none, being read, read (its `data:` URL), or refused (why). */
export type Chosen =
  | { kind: "none" }
  | { kind: "reading"; name: string; size: number }
  | { kind: "ready"; name: string; size: number; url: string }
  | { kind: "failed"; name: string; size: number; why: string };

/** A file's field: the file chosen, why it cannot go (its own reason first, then `problem`). */
export function FileField({
  id,
  label,
  name,
  accept,
  optional = false,
  chosen,
  problem,
  onChoose,
}: {
  id: string;
  label: string;
  name: string;
  accept: string;
  optional?: boolean;
  chosen: Chosen;
  problem?: string | undefined;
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
        ) : undefined
      }
      error={chosen.kind === "failed" ? chosen.why : problem}
    >
      <FilePick
        name={name}
        accept={accept}
        file={chosen.kind === "none" ? null : { name: chosen.name, size: chosen.size }}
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
  const [chosen, setChosen] = useState<Chosen>({ kind: "none" });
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
    dataUrlOf(f).then(
      (url) => {
        if (n === turn.current) setChosen({ kind: "ready", name: f.name, size: f.size, url });
      },
      (e: unknown) => {
        if (n === turn.current) setChosen({ kind: "failed", name: f.name, size: f.size, why: errorText(e) });
      },
    );
  };
  return [chosen, choose];
}
