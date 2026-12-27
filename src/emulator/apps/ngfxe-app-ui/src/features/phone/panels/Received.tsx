// SPDX-License-Identifier: MPL-2.0
// The files the running phone sent to the PC, in the card beside the phone (`InstallPanel.tsx`): each a row
// (`QueueRow.tsx`) with a small picture where it is one, its facts, *Save* and a ×. Nothing of them is written before a
// press, the page says how long they are kept, and one that isn't saved goes only once its row has asked.

import { CheckIcon, SaveIcon } from "lucide-react";

import { Thumb, type Thumbs } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress } from "@ngfxe/ui-kit/components/form";
import { List } from "@ngfxe/ui-kit/components/list";

import type { ReceivedFile } from "../../../core/types";
import {
  came,
  camePercent,
  DELETE_UNSAVED,
  FROM_THE_PHONE,
  isHere,
  KEPT_UNTIL,
  nameOfCame,
} from "../../../model/content/came";
import { saveWords } from "../../../model/files/words";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore, useCore } from "../../../store/context";
import { QueueHead } from "./QueueHead";
import { QueueRow } from "./QueueRow";
import { RowX } from "./RowX";
import { SaveAllCame } from "./SaveAllCame";

/** What a person has under way in the list: the row that is open, the one that asks, each by its file. */
interface Hands {
  opened: string | number | null;
  onOpen: (id: string | null) => void;
  asked: string | null;
  onAsk: (id: string | null) => void;
}

function Row({
  file,
  thumbs,
  lit,
  opened,
  onOpen,
  asked,
  onAsk,
}: { file: ReceivedFile; thumbs: Thumbs; lit: boolean } & Hands) {
  const store = useAppStore();
  const core = useCore();
  const saved = useApp((s) => s.content.savedCame.has(file.id));
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const busy = useApp((s) => s.phoneFiles[""]?.busy != null);
  const name = nameOfCame(file);
  const said = came(file, saved);
  const p = camePercent(file);
  const save = saveWords(saved, asks);
  const coming = file.stage.stage === "coming";
  const bad = said.tone === "bad";
  const open = opened === file.id;
  // nothing of it is anywhere else
  const asking = asked === file.id && isHere(file) && !saved;
  const remove = () => {
    store.getState().clearReceived([file.id]);
  };
  return (
    <QueueRow
      // its picture once all of it is here
      thumb={
        <Thumb
          file={{ ...file, kind: isHere(file) ? file.kind : "unknown", marks: [] }}
          symbol={file.kind}
          thumbs={thumbs}
          version={file.stage.stage}
          kinds={core.pictures?.kinds ?? []}
        />
      }
      name={name}
      tone={asking ? "step" : said.tone}
      lead={asking ? DELETE_UNSAVED : bad ? undefined : said.line}
      facts={asking ? [] : said.facts}
      // the bytes coming in are not read out
      live={coming ? "off" : "polite"}
      why={bad ? said.line : undefined}
      bar={coming && p !== null ? <Progress value={p} aria-label={`${name}: here`} /> : null}
      opens={{
        open,
        choice: false,
        toggle: () => {
          onOpen(open ? null : file.id);
        },
      }}
      lit={lit}
      end={
        asking ? (
          <span className="flex gap-1">
            <Button
              variant="destructive-soft"
              size="xs"
              aria-label={`Delete ${name} without saving`}
              data-delete-came=""
              onClick={remove}
            >
              Delete
            </Button>
            <Button
              variant="ghost"
              size="xs"
              aria-label={`Keep ${name}`}
              data-keep-came=""
              onClick={() => {
                onAsk(null);
              }}
            >
              Keep
            </Button>
          </span>
        ) : (
          <>
            {isHere(file) ? (
              <Button
                variant={saved ? "ghost" : "outline"}
                size="xs"
                aria-label={`${save}: ${name}`}
                disabled={busy}
                data-save-came=""
                onClick={() => {
                  void store.getState().saveReceived([file.id]);
                }}
              >
                {saved ? <CheckIcon /> : <SaveIcon />} {save}
              </Button>
            ) : null}
            {coming ? null : (
              <RowX
                tip="Remove"
                name={name}
                data-clear-came=""
                onClick={() => {
                  if (isHere(file) && !saved) onAsk(file.id);
                  else remove();
                }}
              />
            )}
          </>
        )
      }
      data-came={file.id}
      data-stage={file.stage.stage}
      data-saved={saved ? "" : undefined}
    />
  );
}

/** The files that came, the newest first, under their heading and how long they are kept. */
export function Received({ thumbs, lit, ...hands }: { thumbs: Thumbs; lit: ReadonlySet<string> } & Hands) {
  const files = useApp((s) => s.content.came?.files) ?? [];
  const saved = useApp((s) => s.content.savedCame);
  if (files.length === 0) return null;
  return (
    <section className="flex shrink-0 flex-col gap-1" aria-label={FROM_THE_PHONE} data-came-list="">
      <QueueHead
        words={FROM_THE_PHONE}
        count={files.filter(isHere).length}
        button={<SaveAllCame />}
        open={files.some((f) => f.id === hands.opened)}
      />
      {files.some((f) => isHere(f) && !saved.has(f.id)) ? (
        <span className="pb-1 text-note text-muted-foreground">{KEPT_UNTIL}</span>
      ) : null}
      <List asChild>
        <ul>
          {files.toReversed().map((f) => (
            <Row key={f.id} file={f} thumbs={thumbs} lit={lit.has(f.id)} {...hands} />
          ))}
        </ul>
      </List>
    </section>
  );
}
