// SPDX-License-Identifier: MPL-2.0
// A file's preview: its picture, or where its kind has none its icon and what its host offers instead; then its marks
// and its facts. Every kind comes through here, so a kind that gets a viewer of its own later replaces its icon and
// nothing else. A refusal is a sentence, never a broken viewer. The host has the file's bytes and its Save.

import { useEffect, useState, type ReactNode } from "react";

import { Spinner } from "@ngfxe/ui-kit/components/form";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";

import { KindIcon } from "./KindIcon";
import { badgesOf, MarkBadges } from "./MarkBadges";
import {
  decode,
  letGo,
  NO_PREVIEW,
  PictureProblem,
  shownAsPicture,
  DAMAGED,
  type Decoder,
  type Picture,
} from "./pictures";
import { PictureView } from "./PictureView";
import type { Fact, FileKind, PreviewInput } from "./types";
import { factsOf, kindWords, mediumOf } from "./words";

/** What a file's bytes made: its picture, or why there is none. */
type Shown = { of: Blob; picture: Picture } | { of: Blob; problem: string } | null;

/** The picture of `input`'s bytes, decoded as they come and let go as they go. */
function usePicture(input: PreviewInput, wanted: boolean, decoder: Decoder | null): Shown {
  const [shown, setShown] = useState<Shown>(null);
  const bytes = input.bytes ?? null;
  const kind = input.file.kind;
  useEffect(() => {
    if (!wanted || bytes === null) return;
    let gone = false;
    let mine: Picture | null = null;
    decode(kind, bytes, decoder).then(
      (picture) => {
        if (gone) {
          letGo(picture);
          return;
        }
        mine = picture;
        setShown({ of: bytes, picture });
      },
      (e: unknown) => {
        if (!gone) setShown({ of: bytes, problem: e instanceof PictureProblem ? e.message : DAMAGED });
      },
    );
    return () => {
      gone = true;
      if (mine !== null) letGo(mine);
    };
  }, [wanted, bytes, kind, decoder]);
  return shown !== null && shown.of === bytes ? shown : null;
}

/** Where a viewer would stand: the kind's icon and a line, in a low box of its own. */
function Nothing({ kind, children }: { kind: FileKind; children?: ReactNode }) {
  return (
    <div
      className="flex w-full flex-col items-center justify-center gap-3 rounded-lg bg-tint px-6 py-10 text-center text-body text-muted-foreground"
      data-slot="no-preview"
    >
      <KindIcon kind={kind} className="size-icon" />
      {children}
    </div>
  );
}

/** `formatSize`: the host's sizes (KB in the app, KiB in the studio); `facts`: the host's own, after the file's;
 *  `decoder`, `kinds`: the host's decoder and the kinds it shows beside the page's own; `fallback`: what stands for a
 *  kind with no preview (none: a sentence). */
export function Preview({
  input,
  formatSize,
  facts = [],
  decoder = null,
  kinds,
  fallback,
}: {
  input: PreviewInput;
  formatSize: (bytes: number) => string;
  facts?: readonly Fact[];
  decoder?: Decoder | null;
  kinds?: readonly FileKind[];
  fallback?: ReactNode;
}) {
  const { file } = input;
  const wanted = shownAsPicture(file.kind, kinds);
  const shown = usePicture(input, wanted, decoder);
  const problem = input.problem ?? (shown !== null && "problem" in shown ? shown.problem : null);
  const picture = shown !== null && "picture" in shown ? shown.picture : null;
  const name = file.name ?? kindWords(file.kind);
  return (
    <div className="@container flex min-w-0 flex-col gap-4" data-slot="preview" data-kind={file.kind}>
      {problem !== null ? (
        <Nothing kind={file.kind}>
          <p role="note">{problem}</p>
        </Nothing>
      ) : picture !== null ? (
        <PictureView key={file.id} picture={picture} name={name} />
      ) : wanted ? (
        <div
          className="flex aspect-4/3 w-full items-center justify-center rounded-lg bg-tint text-muted-foreground"
          style={{ maxHeight: "calc(var(--view-h) * 0.5)" }}
          role="status"
          aria-label="Opening"
        >
          <Spinner />
        </div>
      ) : (
        <Nothing kind={file.kind}>
          {fallback ?? (mediumOf(file.kind) === "picture" ? <p role="note">{NO_PREVIEW}</p> : null)}
        </Nothing>
      )}
      {picture?.cut === true ? (
        <p className="text-note text-muted-foreground" role="note">
          This {kindWords(file.kind).split(" ")[0]} is cut short after frame {picture.frames.length}; the frames before
          it are shown.
        </p>
      ) : null}
      {badgesOf(file.marks).length === 0 ? null : (
        <div className="flex flex-wrap gap-1.5">
          <MarkBadges marks={file.marks} />
        </div>
      )}
      <KeyValueList>
        {factsOf(
          file,
          formatSize,
          facts,
          picture === null ? null : { width: picture.width, height: picture.height, frames: picture.frames.length },
        ).map((f) => (
          <KeyValue key={`${f.name} ${f.value}`} label={f.name}>
            <span className="wrap-break-word">{f.value}</span>
          </KeyValue>
        ))}
      </KeyValueList>
    </div>
  );
}
