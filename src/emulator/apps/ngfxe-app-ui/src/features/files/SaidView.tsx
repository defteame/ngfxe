// SPDX-License-Identifier: MPL-2.0
// A message of a conversation: a text, or a multimedia message with its subject and its parts: a picture as a tile, a text
// as words, the rest by name. A part opens its preview, and the message is saved whole with its own button.

import { CheckIcon, SaveIcon } from "lucide-react";

import { KindIcon, kindWords, MarkBadges, shownAsPicture, Thumb, type Thumbs } from "@ngfxe/preview";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { formatSize } from "@ngfxe/ui-kit/format";
import { cn } from "@ngfxe/ui-kit/utils";

import type { MultimediaMessage, TextMessage } from "../../core/types";
import { fileMark } from "../../model/files/listing";
import { partsOf, type Said } from "../../model/files/personal";
import { phoneDate, saveWords } from "../../model/files/words";
import { useAppStore } from "../../store/context";
import { TextWords } from "./TextWords";
import type { Files } from "./useFiles";

const OPENS = cn(interactive({ fill: "quiet", icon: "none" }), "flex max-w-full min-w-0 rounded-md text-left");

const WORDS = "text-body wrap-anywhere whitespace-pre-wrap select-text";

function Multimedia({
  f,
  m,
  tiles,
  onOpen,
}: {
  f: Files;
  m: MultimediaMessage;
  tiles: Thumbs;
  onOpen: (id: string) => void;
}) {
  const kinds = f.pictures?.kinds ?? [];
  return (
    <>
      {m.subject === undefined ? null : (
        <p className="text-body font-strong wrap-anywhere" dir="auto">
          {m.subject}
        </p>
      )}
      {partsOf(m).map((p) =>
        p.text !== undefined ? (
          <p key={p.id} className={WORDS} dir="auto">
            {p.text}
          </p>
        ) : (
          <button
            key={p.id}
            type="button"
            className={OPENS}
            aria-label={`Open ${p.name ?? "the part"}`}
            data-part={p.id}
            onClick={() => {
              onOpen(p.id);
            }}
          >
            {shownAsPicture(p.kind, kinds) ? (
              <Thumb
                file={p}
                thumbs={tiles}
                version={m.crc}
                kinds={kinds}
                className="aspect-square h-auto w-40 max-w-full"
              />
            ) : (
              <span className="flex min-w-0 items-center gap-2.5 p-1.5">
                <KindIcon kind={p.kind} className="size-icon shrink-0 text-muted-foreground" />
                <span className="flex min-w-0 flex-col">
                  <span className="text-body wrap-anywhere">{p.name ?? kindWords(p.kind)}</span>
                  <span className="text-note text-muted-foreground tabular-nums">
                    {kindWords(p.kind)} · {formatSize(p.size)}
                  </span>
                </span>
              </span>
            )}
          </button>
        ),
      )}
    </>
  );
}

const KIND: Record<TextMessage["kind"], string | null> = {
  received: null,
  sent: null,
  draft: "Not sent",
  report: "Delivery report",
};

/** What stands under a message: when, what it is where that is out of the ordinary, and where it is kept. */
function aboutOf(s: Said): string {
  const more = s.mms === undefined ? [KIND[s.text.m.kind], s.text.m.keeper === "sim" ? "SIM card" : null] : [];
  return [phoneDate(s.time), ...more].filter((x) => x !== null && x !== "").join(" · ");
}

function SaveMessage({ f, m }: { f: Files; m: MultimediaMessage }) {
  const store = useAppStore();
  const saving = f.busy?.what === "save" && f.busy.ids.length === 1 && f.busy.ids[0] === m.id;
  const saved = f.saved.has(fileMark(m));
  const save = saveWords(saved, f.asks);
  return (
    <Tip tip={save}>
      <Button
        variant="ghost"
        size="icon-sm"
        pull="end"
        aria-label={`${save}: this message`}
        loading={saving}
        disabled={f.busy !== null && !saving}
        data-save-message=""
        onClick={() => {
          if (!saving) void store.getState().saveFiles(f.phone, [m.id]);
        }}
      >
        {saved ? <CheckIcon /> : <SaveIcon />}
      </Button>
    </Tip>
  );
}

export function SaidView({
  f,
  said,
  tiles,
  onOpen,
}: {
  f: Files;
  said: Said;
  tiles: Thumbs;
  onOpen: (id: string) => void;
}) {
  const { text, mms } = said;
  return (
    <li
      className={cn(
        "flex w-fit max-w-5/6 scroll-mb-32 flex-col gap-1.5 rounded-lg px-3 py-2",
        said.sent ? "self-end bg-primary-tint" : "self-start bg-tint",
      )}
      data-said={text === undefined ? "mms" : text.m.kind}
    >
      {text === undefined ? <Multimedia f={f} m={mms} tiles={tiles} onOpen={onOpen} /> : <TextWords m={text.m} />}
      <div className="flex items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 text-note text-muted-foreground tabular-nums">
          {aboutOf(said)}
          {text?.m.unread === true ? <Badge size="note">Unread</Badge> : null}
          <MarkBadges marks={mms?.marks ?? []} />
        </div>
        {mms === undefined ? null : <SaveMessage f={f} m={mms} />}
      </div>
    </li>
  );
}
