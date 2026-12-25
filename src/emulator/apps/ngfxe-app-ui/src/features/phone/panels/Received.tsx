// SPDX-License-Identifier: MPL-2.0
// The files the running phone sent to the PC, in the card beside the phone (`InstallPanel.tsx`): each with a small
// picture where it is one, its facts, *Save* and *Clear*. Nothing of them is written before a press, and the page says how
// long they are kept.

import { CheckIcon, SaveIcon, XIcon } from "lucide-react";
import { useEffect, useMemo, useRef } from "react";

import { Thumb, Thumbs } from "@ngfxe/preview";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Progress } from "@ngfxe/ui-kit/components/form";
import { LIST_ROW_LINE, List } from "@ngfxe/ui-kit/components/list";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import type { ReceivedFile } from "../../../core/types";
import { came, camePercent, FROM_THE_PHONE, isHere, KEPT_UNTIL, nameOfCame } from "../../../model/content/came";
import { saveWords } from "../../../model/files/words";
import { hostCan } from "../../../store/can";
import { useApp, useAppStore, useCore } from "../../../store/context";
import { SaveAllCame } from "./SaveAllCame";

const TONES = { quiet: "", good: "text-success", bad: "text-destructive" } as const;

function Row({ file, thumbs, asks, busy }: { file: ReceivedFile; thumbs: Thumbs; asks: boolean; busy: boolean }) {
  const store = useAppStore();
  const core = useCore();
  const saved = useApp((s) => s.content.savedCame.has(file.id));
  const name = nameOfCame(file);
  const said = came(file, saved);
  const p = camePercent(file);
  const save = saveWords(saved, asks);
  const coming = file.stage.stage === "coming";
  return (
    <li
      className={cn("flex items-center gap-2.5 px-row-x py-2", LIST_ROW_LINE)}
      aria-label={name}
      data-came={file.id}
      data-stage={file.stage.stage}
      data-saved={saved ? "" : undefined}
    >
      {/* its picture once all of it is here */}
      <Thumb
        file={{ ...file, kind: isHere(file) ? file.kind : "unknown", marks: [] }}
        symbol={file.kind}
        thumbs={thumbs}
        version={file.stage.stage}
        kinds={core.pictures?.kinds ?? []}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <span className="truncate text-body font-medium" title={name} dir="auto">
          {name}
        </span>
        <span
          className="text-note text-muted-foreground tabular-nums"
          role="status"
          // the bytes coming in are not read out
          aria-live={coming ? "off" : "polite"}
        >
          {said.line === undefined ? null : <span className={cn("font-medium", TONES[said.tone])}>{said.line}</span>}
          {said.line !== undefined && said.facts.length > 0 ? " · " : null}
          {said.facts.join(" · ")}
        </span>
        {coming && p !== null ? <Progress value={p} aria-label={`${name}: here`} /> : null}
      </div>
      <div className="-mr-1 flex shrink-0 items-center">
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
          <Tip tip="Clear">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label={`Clear: ${name}`}
              data-clear-came=""
              onClick={() => {
                store.getState().clearReceived([file.id]);
              }}
            >
              <XIcon />
            </Button>
          </Tip>
        )}
      </div>
    </li>
  );
}

/** The files that came, the newest first. `headed`: the card's own heading says where they are from. */
export function Received({ headed }: { headed: boolean }) {
  const view = useApp((s) => s.content.came);
  const files = view?.files ?? [];
  const saved = useApp((s) => s.content.savedCame);
  const asks = useApp((s) => hostCan(s, "host_dialogs"));
  const busy = useApp((s) => s.phoneFiles[""]?.busy != null);
  const store = useAppStore();
  const { pictures } = useCore();
  const thumbs = useMemo(
    () => new Thumbs({ bytes: (f) => store.getState().fileBytes("", f.id), decoder: pictures?.decode ?? null }),
    [store, pictures],
  );
  // a row's button pressed with the keyboard goes with its row, or is off while its file is saved: the focus stays at its
  // place in the list
  const box = useRef<HTMLElement>(null);
  const pressed = useRef<{ row: number; button: string } | null>(null);
  useEffect(() => {
    const at = pressed.current;
    if (at === null || busy) return;
    if (document.activeElement !== document.body) return;
    pressed.current = null;
    const rows = box.current?.querySelectorAll("[data-came]") ?? [];
    rows[Math.min(at.row, rows.length - 1)]?.querySelector<HTMLElement>(at.button)?.focus();
  }, [view, busy]);
  if (files.length === 0) return null;
  return (
    <section
      ref={box}
      className="flex shrink-0 flex-col gap-2"
      aria-label={FROM_THE_PHONE}
      data-came-list=""
      onClickCapture={(e) => {
        const of = (sel: string) => (e.target as Element).closest(sel);
        const button = ["[data-save-came]", "[data-clear-came]"].find(of);
        const row = of("[data-came]");
        pressed.current =
          e.detail === 0 && button !== undefined && row?.parentElement
            ? { row: [...row.parentElement.children].indexOf(row), button }
            : null;
      }}
    >
      {headed ? null : (
        <div className="flex min-h-control-sm items-center gap-2">
          <h3 className="mr-auto text-body font-medium">{FROM_THE_PHONE}</h3>
          <SaveAllCame />
        </div>
      )}
      <List>
        {files.toReversed().map((f) => (
          <Row key={f.id} file={f} thumbs={thumbs} asks={asks} busy={busy} />
        ))}
      </List>
      {files.some((f) => isHere(f) && !saved.has(f.id)) ? (
        <span className="text-note text-muted-foreground">{KEPT_UNTIL}</span>
      ) : null}
    </section>
  );
}
