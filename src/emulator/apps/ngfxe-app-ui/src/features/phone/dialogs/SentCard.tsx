// SPDX-License-Identifier: MPL-2.0
// A message the running phone sent, as a card in its list (the sent multimedia messages, the sent e-mail): its
// recipients, subject, pictures, texts and files, the folder it was kept in, and Save and Send back.

import { CheckIcon, ReplyIcon, SaveIcon } from "lucide-react";
import { useId, type ReactNode } from "react";

import { cn } from "@ngfxe/ui-kit/utils";
import { LIST_ROW_LINE } from "@ngfxe/ui-kit/components/list";
import { Button } from "@ngfxe/ui-kit/components/button";
import { PathLine } from "@ngfxe/ui-kit/components/path-line";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import { folderPlace } from "../../../model/status/aboutFacts";

/** A file's row: its name, media type and size, and whether only the phone's folder has it. */
interface FileRow {
  name: string;
  type: string;
  size: number;
  folderOnly?: boolean;
}

/** What the card shows and does. */
interface SentCardProps {
  title: ReactNode;
  to: readonly string[];
  subject: string;
  pictures: readonly { name: string; url: string }[];
  texts: readonly string[];
  /** The files named under it, and the list's name; none: no list. */
  files: { label: string; rows: readonly FileRow[] };
  folder: string;
  saved: boolean;
  /** The page has something of it to save. */
  savable: boolean;
  onSave: () => void;
  onBack: () => void;
}

export function SentCard(c: SentCardProps) {
  const labelled = useId();
  return (
    <li className={cn("flex flex-col gap-2 px-4 py-3", LIST_ROW_LINE)} aria-labelledby={labelled}>
      <div className="flex flex-wrap items-baseline justify-between gap-x-3">
        <h3 id={labelled} className="font-heading text-section-title font-semibold">
          {c.title}
        </h3>
        <span className="min-w-0 text-note break-words text-muted-foreground">
          To {c.to.length === 0 ? "nobody" : c.to.join(", ")}
        </span>
      </div>
      <p className="text-body">
        <span className="text-muted-foreground">Subject: </span>
        {c.subject === "" ? <span className="text-muted-foreground">none</span> : c.subject}
      </p>
      {c.pictures.length === 0 ? null : (
        <div className="flex flex-wrap gap-2">
          {c.pictures.map((p) => (
            <img
              key={p.name}
              src={p.url}
              alt={p.name}
              className="max-h-40 max-w-full rounded-md border bg-tint object-contain"
            />
          ))}
        </div>
      )}
      {c.texts.map((t, i) => (
        <p key={i} className="rounded-md bg-tint px-2.5 py-1.5 text-body whitespace-pre-wrap">
          {t}
        </p>
      ))}
      {c.files.rows.length === 0 ? null : (
        <ul className="flex flex-col gap-0.5 text-note text-muted-foreground" aria-label={c.files.label}>
          {c.files.rows.map((f) => (
            <li key={f.name} className="flex flex-wrap gap-x-2">
              <span className="font-mono text-foreground">{f.name}</span>
              <span>{f.type}</span>
              <span className="tabular-nums" title={formatBytes(f.size)}>
                {formatSize(f.size)}
              </span>
              {f.folderOnly === true ? <span>(files only)</span> : null}
            </li>
          ))}
        </ul>
      )}
      <PathLine {...folderPlace(c.folder)} />
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" disabled={!c.savable} onClick={c.onSave}>
          {c.saved ? <CheckIcon /> : <SaveIcon />} {c.saved ? "Save again" : "Save"}
        </Button>
        <Button size="sm" variant="outline" onClick={c.onBack}>
          <ReplyIcon /> Send back
        </Button>
        {c.savable ? null : <span className="text-note text-muted-foreground">Nothing to save</span>}
      </div>
    </li>
  );
}
