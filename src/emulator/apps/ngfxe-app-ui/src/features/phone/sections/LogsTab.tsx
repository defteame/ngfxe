// SPDX-License-Identifier: MPL-2.0
// The menu's Logs section: the host links' lines and the emulator's log, each line once with how often it came
// (`../../../model/log/book.ts`). Developer lines (the hardware models' checks, the firmware's trace:
// `../../../model/log/lines.ts`) show only with *Developer lines* on (a switch above the log, kept per browser, off by
// default), the note saying how many are hidden. Copy and Save take every line as printed, developer lines too, none
// collapsed. The log fills the panel's height. The view is told once a frame while lines come, and redraws only the
// lines that moved.

import { CodeBlock } from "@ngfxe/ui-kit/components/code-block";
import { CopyIcon, DownloadIcon } from "lucide-react";
import { useCallback, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { ToggleRow } from "@ngfxe/ui-kit/components/form-row";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { droppedText, hiddenText } from "../../../model/log/words";
import { useApp, useAppStore } from "../../../store/context";
import { type PhoneSession } from "../../../store/store";
import { Group } from "./Group";
import { LogLine } from "./LogLine";

/** How near its end (px) the log keeps following new lines; scrolled further up, it stays put. */
const FOLLOW_PX = 24;

export function LogsTab({ phone }: { phone: PhoneSession }) {
  const store = useAppStore();
  const book = useApp((s) => s.logBook);
  const links = useApp((s) => s.phoneLinks);
  const dev = useApp((s) => s.devDetails);
  const version = useSyncExternalStore(book.subscribe, book.version);
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set());
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  }, [version, dev]);
  const toggle = useCallback((n: number) => {
    setOpen((was) => {
      const next = new Set(was);
      if (!next.delete(n)) next.add(n);
      return next;
    });
  }, []);
  const shown = book.entries().filter((e) => dev || !e.dev);
  const dropped = dev ? book.dropped : book.dropped - book.droppedDev;
  const act = store.getState;
  const copy = () => {
    act().copyText(act().logText(), "Log");
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-5">
      {links.length > 0 ? (
        <Group title={phone.face.abilities.infrared ? "Cable and infrared links" : "Cable link"}>
          <CodeBlock height="short">{links.join("\n")}</CodeBlock>
        </Group>
      ) : null}
      {/* the log takes the room the section leaves (a full sheet, a tall panel), at least ten lines */}
      <section className="flex min-h-0 grow flex-col gap-1" aria-labelledby={`${id}-log`} data-menu-group="log">
        <SectionHead
          titleId={`${id}-log`}
          actions={
            <>
              <Button variant="ghost" size="sm" disabled={book.lines === 0} onClick={copy} data-log-copy="">
                <CopyIcon /> Copy
              </Button>
              <Button
                variant="ghost"
                size="sm"
                pull="end"
                disabled={book.lines === 0}
                onClick={() => {
                  act().saveLog();
                }}
                data-log-save=""
              >
                <DownloadIcon /> Save
              </Button>
            </>
          }
        >
          Log
        </SectionHead>
        <div className="flex min-h-0 grow flex-col gap-2">
          <ToggleRow
            checked={dev}
            data-log-dev-switch=""
            note={!dev && book.devLines > 0 ? hiddenText(book.devLines) : undefined}
            noteData={{ "data-log-hidden": "" }}
            onCheckedChange={(v) => {
              act().setDevDetails(v);
            }}
          >
            Developer lines
          </ToggleRow>
          <div
            ref={box}
            role="log"
            aria-live="off"
            className="grow basis-40 overflow-auto rounded-lg border bg-tint p-3 font-mono text-note"
            data-log=""
            onScroll={(ev) => {
              const el = ev.currentTarget;
              follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < FOLLOW_PX;
            }}
          >
            {dropped > 0 ? (
              <p className="mb-1 font-sans text-muted-foreground" data-log-dropped="">
                {droppedText(dropped)}
              </p>
            ) : null}
            {shown.length === 0 ? (
              <p className="text-muted-foreground">
                {book.lines === 0 ? "(nothing yet)" : "(developer lines only, so far)"}
              </p>
            ) : (
              shown.map((e) => <LogLine key={e.id} entry={e} rev={e.rev} open={open.has(e.id)} onToggle={toggle} />)
            )}
          </div>
        </div>
      </section>
    </div>
  );
}
