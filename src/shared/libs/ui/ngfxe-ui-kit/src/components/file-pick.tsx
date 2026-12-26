// SPDX-License-Identifier: MPL-2.0
// A file chosen in a dialog (a multimedia message's picture, a Java app, a skin's picture): before a choice an outline
// Choose…; after it, the file's name and size (its bytes in the size's tooltip), an outline Replace… and a ghost Remove,
// a picture with its thumbnail first. Either button opens the system's file picker; the name wraps, never cut. `words`
// overrides the words.

import { useRef, type ReactNode } from "react";

import { formatBytes, formatSize } from "../format";
import { cn } from "../utils";
import { Button } from "./button";

/** A file as the pick shows it: its name and its size in bytes. */
interface Picked {
  name: string;
  size: number;
}

/** The pick's buttons' words. */
interface PickWords {
  choose: string;
  replace: string;
  remove: string;
}

const WORDS: PickWords = { choose: "Choose…", replace: "Replace…", remove: "Remove" };

/** A file chosen: `file` (or none), `onPick`, `onRemove`; `accept` the picker's types; `thumbnail` a picture's
 *  address, drawn before the name; `id` the Choose… button's (for a field's label); `inputLabel` the file input's name
 *  (where a test hands it a file); `name` the file input's. */
function FilePick({
  file,
  onPick,
  onRemove,
  accept,
  thumbnail,
  id,
  inputLabel,
  name,
  disabled = false,
  words: given,
  className,
}: {
  file: Picked | null;
  onPick: (file: File) => void;
  onRemove?: () => void;
  accept?: string;
  thumbnail?: string;
  id?: string;
  inputLabel?: string;
  name?: string;
  disabled?: boolean;
  words?: Partial<PickWords>;
  className?: string;
}) {
  const input = useRef<HTMLInputElement>(null);
  const words = { ...WORDS, ...given };
  const pick = () => {
    input.current?.click();
  };
  let shown: ReactNode;
  if (file === null) {
    shown = (
      <Button id={id} type="button" variant="outline" disabled={disabled} onClick={pick} className="self-start">
        {words.choose}
      </Button>
    );
  } else {
    shown = (
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
        <span className="flex min-w-0 flex-1 items-center gap-2.5">
          {thumbnail === undefined ? null : (
            <img
              src={thumbnail}
              alt=""
              data-slot="file-pick-thumbnail"
              className="size-control shrink-0 rounded-md border border-border bg-muted object-contain"
            />
          )}
          <span className="min-w-0 text-body wrap-break-word" data-slot="file-pick-name">
            {file.name}
            <span className="text-muted-foreground" aria-hidden="true">
              {" · "}
            </span>
            <span className="whitespace-nowrap text-muted-foreground tabular-nums" title={formatBytes(file.size)}>
              {formatSize(file.size)}
            </span>
          </span>
        </span>
        <span className="flex shrink-0 items-center gap-2">
          <Button id={id} type="button" variant="outline" size="sm" disabled={disabled} onClick={pick}>
            {words.replace}
          </Button>
          {onRemove === undefined ? null : (
            <Button type="button" variant="ghost" size="sm" disabled={disabled} onClick={onRemove}>
              {words.remove}
            </Button>
          )}
        </span>
      </div>
    );
  }
  return (
    <div data-slot="file-pick" className={cn("flex min-w-0 flex-col", className)}>
      {shown}
      <input
        ref={input}
        type="file"
        hidden
        tabIndex={-1}
        {...(inputLabel === undefined ? {} : { "aria-label": inputLabel })}
        {...(accept === undefined ? {} : { accept })}
        {...(name === undefined ? {} : { name })}
        onChange={(e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (f !== undefined) onPick(f);
        }}
      />
    </div>
  );
}

export { FilePick };
