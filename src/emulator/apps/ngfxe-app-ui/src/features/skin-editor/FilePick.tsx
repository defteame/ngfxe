// SPDX-License-Identifier: MPL-2.0
// A file chosen in an editor's dialog: the kit's (`FilePick`: Choose…, then the file's name and size and
// Replace…), never the browser's own file control, whose words and look are the browser's. The system's chooser is a
// hidden `input[type=file]` named by `label` (the browser's scenes set its files directly); the size is the one picked
// last.

import { useState } from "react";

import { FilePick as KitFilePick } from "@ngfxe/ui-kit/components/file-pick";

export function FilePick(p: {
  /** What the file is, the chooser's name: `SVG drawing`. */
  readonly label: string;
  /** The files it takes, as `accept` lists them. */
  readonly accept: string;
  /** The file chosen so far, by its name; none yet. */
  readonly chosen: string | null;
  readonly onPick: (file: File) => void;
  /** The words of its button once a file is chosen (`Replace…` where none are given). */
  readonly again?: string;
  /** The Choose… button's id (a field's label names it). */
  readonly id?: string;
}) {
  const [size, setSize] = useState(0);
  return (
    <KitFilePick
      file={p.chosen === null ? null : { name: p.chosen, size }}
      accept={p.accept}
      inputLabel={p.label}
      {...(p.id === undefined ? {} : { id: p.id })}
      {...(p.again === undefined ? {} : { words: { replace: p.again } })}
      onPick={(file) => {
        setSize(file.size);
        p.onPick(file);
      }}
    />
  );
}
