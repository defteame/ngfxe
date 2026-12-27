// SPDX-License-Identifier: MPL-2.0
// *Export all content…*: all a phone holds, as one package in open formats: every kind ticked, each with how many and how
// much, and the one switch for what came with the phone. A running phone's contacts, messages, calendar and calls are
// read first, over its cable (`./ExportReading.tsx`); a phone that does not run lists them, not to be ticked. Those a phone
// keeps in its files are there as the files are, whether it runs or not. Closed while it runs, it goes on, and opens again at
// how far it has come.

import { CheckIcon } from "lucide-react";
import { useEffect, useMemo, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { CheckRow } from "@ngfxe/ui-kit/components/form-row";
import { PathLine } from "@ngfxe/ui-kit/components/path-line";
import { count, formatSize } from "@ngfxe/ui-kit/format";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import type { FileGroup, FilesSaved, PersonalList } from "../../core/types";
import {
  exportRows,
  groupName,
  isPrebuilt,
  listName,
  LISTS,
  listsGiven,
  tally,
  type ExportRow,
} from "../../model/files/listing";
import { drivesTally, fileSystemName } from "../../model/files/fileSystem";
import { onCard } from "../../model/files/memoryCard";
import { heldOf } from "../../model/files/personal";
import {
  heldWords,
  listingWords,
  NOT_INCLUDED,
  ONLY_IN_SYSTEM,
  onlyThose,
  OTHERS,
  START_TO_INCLUDE,
  staysWords,
  SYSTEM_HOLDS,
} from "../../model/files/words";
import { sentence } from "../../shared/lib/text";
import { faceOf, hostCan, keepsInFiles } from "../../store/can";
import { useApp, useAppStore, useCore } from "../../store/context";
import { keptLists } from "../../store/kept";
import { cardOf } from "../../store/phones";
import { ExportReading } from "./ExportReading";
import { PrebuiltSwitch } from "./PrebuiltSwitch";
import { Saving } from "./Saving";

/** How many of the files left out are named here; the README names them all. */
const NAMED = 20;

/** What an export did: what was written and where, what of the phone's lists is not in it, and each file left out with why. */
function Done({ done }: { done: FilesSaved & { short: readonly string[] } }) {
  const left = done.left_out ?? [];
  return (
    <div className="flex flex-col gap-3" data-export-done="">
      <div className="flex items-start gap-2.5" role="status">
        <span className="flex h-(--text-body--line-height) shrink-0 items-center text-success">
          <CheckIcon aria-hidden="true" className="size-icon-sm" />
        </span>
        <div className="flex min-w-0 flex-col gap-0.5">
          <p className="text-body tabular-nums">
            Exported {count(done.files, "file")} · {formatSize(done.bytes)}
          </p>
          <PathLine path={done.path ?? done.name} />
        </div>
      </div>
      {done.short.map((w) => (
        <p key={w} className="text-body" role="note" data-export-short="">
          {w}
        </p>
      ))}
      {left.length === 0 ? null : (
        <div className="flex flex-col gap-1" role="note">
          <p className="text-body">{count(left.length, "file")} left out:</p>
          <ul className="flex flex-col gap-0.5 text-note text-muted-foreground">
            {left.slice(0, NAMED).map((l) => (
              <li key={`${l.name} ${l.why}`} className="wrap-anywhere">
                {l.name}: {sentence(l.why)}
              </li>
            ))}
            {left.length > NAMED ? <li>{left.length - NAMED} more, named in README.txt.</li> : null}
          </ul>
        </div>
      )}
    </div>
  );
}

/** What can be ticked: a kind of files, a list of personal data, or the phone's drives whole. */
type Ticked = FileGroup | `list ${PersonalList}` | "file_system";

/** A list's name beside the kinds of files, which have the multimedia messages among them. */
const listTitle = (list: PersonalList): string =>
  list === "messages" ? "Text messages" : list === "calendar" ? "Calendar, to-do list and notes" : listName(list);

/** How many records a list in the phone's files has, as its row says it. */
const keptWords = (n: number | null): string => (n === null ? "Can't be read" : n === 0 ? "None" : String(n));

/** A kind to export or not, with what the switch leaves of it. */
function Kind({
  id,
  name,
  held,
  can,
  out,
  onChange,
}: {
  id: Ticked;
  name: string;
  /** What there is of it, in words; null where only the phone can say. */
  held: string | null;
  can: boolean;
  out: ReadonlySet<Ticked>;
  onChange: (out: ReadonlySet<Ticked>) => void;
}) {
  const end = held === null ? undefined : <span className="text-note text-muted-foreground tabular-nums">{held}</span>;
  return (
    <CheckRow
      checked={can && !out.has(id)}
      disabled={!can}
      data-export-kind={id}
      end={end}
      onCheckedChange={(on) => {
        const next = new Set(out);
        if (on === true) next.delete(id);
        else next.add(id);
        onChange(next);
      }}
    >
      {name}
    </CheckRow>
  );
}

function Export({ phone, open, onClose }: { phone: string; open: boolean; onClose: () => void }) {
  const store = useAppStore();
  useEffect(() => (open ? store.getState().watchFiles(phone) : undefined), [store, phone, open]);
  const state = useApp((s) => s.phoneFiles[phone]);
  const folders = useApp((s) => hostCan(s, "host_dialogs"));
  const name = useApp((s) => cardOf(s, phone === "" ? (s.phone?.key ?? null) : phone)?.name ?? "");
  const { readPersonal } = useCore();
  // a phone that keeps its lists in its files has those that are read there
  const byCard = useApp((s) => keepsInFiles(s, phone));
  const reads = phone === "" && readPersonal !== undefined && !byCard;
  const face = useApp((s) => faceOf(s, phone));
  const given = useMemo(() => listsGiven(face), [face]);
  const stays = byCard ? null : staysWords(given);
  const unread = useApp((s) => LISTS.map((l) => s.personal[l].row).find((r) => r?.state === "failed") ?? null);
  // the kinds taken out (none as it opens), and whether an export was tried
  const [out, setOut] = useState<ReadonlySet<Ticked>>(() => new Set());
  const [tried, setTried] = useState(false);
  const [zip, setZip] = useState(false);
  // its own choice, whatever the lists show
  const [prebuilt, setPrebuilt] = useState(true);
  const view = state?.view ?? null;
  const busy = state?.busy?.what === "export" ? state.busy : null;
  const done = state?.exported ?? null;
  const ready = view?.state === "ready";
  const known = view?.prebuilt === true;
  const whole = prebuilt || !known;
  const messages = tally(view?.messages ?? []);
  const rows: ExportRow[] = !ready
    ? []
    : [
        ...exportRows(view.files, view.apps ?? [], whole),
        ...(messages.files === 0 ? [] : [{ group: "messages", ...messages, written: messages.files } as const]),
      ];
  const taken = rows.filter((r) => r.files > 0 && !out.has(r.group));
  const kept = byCard ? keptLists(view) : null;
  const inFiles = (l: PersonalList) => heldOf(l, kept?.[l].found?.found ?? null);
  const can = (l: PersonalList) => reads || (inFiles(l) ?? 0) > 0;
  const has = byCard ? LISTS : given;
  const lists = has.filter((l) => can(l) && !out.has(`list ${l}`));
  // the drives, where the phone has them; how much is on them without what came with it, once their lists say it
  const drives = ready ? view.drives : undefined;
  useEffect(() => {
    if (open && !whole && drives !== undefined) void store.getState().readDrives(phone);
  }, [store, phone, open, whole, drives]);
  const driveLists = state?.drives;
  const onDrives = useMemo(
    () => (view?.drives === undefined ? null : drivesTally(view, driveLists ?? {}, whole)),
    [view, driveLists, whole],
  );
  const canSystem = drives !== undefined && onDrives?.files !== 0;
  const system = canSystem && !out.has("file_system");
  const files = taken.reduce((n, r) => n + r.written, system ? (onDrives?.files ?? 0) : 0);
  const bytes = taken.reduce((n, r) => n + r.bytes, system ? (onDrives?.bytes ?? 0) : 0);
  const counted = !system || onDrives !== null;
  const nothing = files === 0 && lists.length === 0 && !system;
  // the phone keeps its contacts and messages in files of its system
  const others = system || lists.length > 0 || taken.some((r) => r.group === "messages");
  const why = !ready
    ? null
    : rows.length === 0 && !has.some(can) && !canSystem
      ? "There is nothing to export yet."
      : nothing
        ? "Tick something to export."
        : null;
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Export all content"
      description={name === "" ? "In open formats, with a README." : `All of ${name}, in open formats, with a README.`}
      footerStart={
        why === null && ready && done === null && busy === null ? (
          <span className="tabular-nums">
            {files === 0 || !counted ? null : `${count(files, "file")} · ${formatSize(bytes)}`}
          </span>
        ) : (
          (why ?? undefined)
        )
      }
      footer={
        done !== null || busy !== null ? (
          <Button variant="outline" onClick={onClose}>
            Close
          </Button>
        ) : (
          <>
            <Button variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button
              disabled={!ready || nothing || state?.busy != null}
              data-export-run=""
              onClick={() => {
                setTried(true);
                void store.getState().exportFiles(
                  phone,
                  {
                    groups: taken.map((r) => r.group),
                    prebuilt: whole,
                    ...(system ? { drives: true } : {}),
                    ...(zip ? { zip } : {}),
                  },
                  lists,
                );
              }}
            >
              {folders ? "Export…" : "Export"}
            </Button>
          </>
        )
      }
    >
      <div className="@container flex flex-col gap-4" data-export-dialog="" aria-busy={!ready || busy !== null}>
        {done !== null ? (
          <Done done={done} />
        ) : busy?.reads !== undefined ? (
          <ExportReading lists={busy.reads} prebuilt={prebuilt} titleOf={listTitle} />
        ) : busy !== null ? (
          <Saving phone={phone} busy={busy} />
        ) : !ready ? (
          <p className="flex items-center gap-2 text-body text-muted-foreground" role="status">
            {view?.state === "failed" ? null : <Spinner size="note" />}
            {listingWords(view)}
          </p>
        ) : (
          <>
            {view.error === undefined ? null : (
              <p className="text-body text-destructive" role="alert" data-export-card-only="">
                {/* a running phone's files as last read are there beside the reason */}
                {view.files.every(onCard) ? `${onlyThose(view)} ` : null}
                {sentence(view.error)}
              </p>
            )}
            {tried && unread !== null ? (
              <p className="text-body text-destructive" role="alert" data-export-unread="">
                {listTitle(unread.list)} could not be read. {unread.why ?? ""} Try again, or untick what can't be read.
              </p>
            ) : null}
            <div className="flex flex-col" role="group" aria-label="What to export">
              {rows.map((r) => (
                <Kind
                  key={r.group}
                  id={r.group}
                  name={groupName(r.group)}
                  held={heldWords(r)}
                  can={r.files > 0}
                  out={out}
                  onChange={setOut}
                />
              ))}
              {has.map((l) => (
                <Kind
                  key={l}
                  id={`list ${l}`}
                  name={listTitle(l)}
                  held={byCard ? keptWords(inFiles(l)) : null}
                  can={can(l)}
                  out={out}
                  onChange={setOut}
                />
              ))}
              {drives === undefined ? null : (
                <Kind
                  id="file_system"
                  name={fileSystemName(view, whole)}
                  held={onDrives === null ? null : heldWords(onDrives)}
                  can={canSystem}
                  out={out}
                  onChange={setOut}
                />
              )}
              {reads || byCard ? null : <p className="text-note text-muted-foreground">{START_TO_INCLUDE}</p>}
              {stays === null ? null : (
                <p className="text-note text-muted-foreground" data-lists-stay="">
                  {stays}
                </p>
              )}
            </div>
            {rows.length === 0 && !has.some(can) && drives === undefined ? null : (
              <div className="flex flex-col gap-1 border-t pt-3">
                {!known || reads || drives !== undefined || view.files.some(isPrebuilt) ? (
                  <PrebuiltSwitch known={known} on={prebuilt} onChange={setPrebuilt} />
                ) : null}
                {folders ? (
                  <CheckRow
                    checked={zip}
                    data-export-zip=""
                    onCheckedChange={(on) => {
                      setZip(on === true);
                    }}
                  >
                    As one zip file
                  </CheckRow>
                ) : null}
              </div>
            )}
          </>
        )}
        <p className="text-note text-muted-foreground" data-not-included="">
          {others ? `${OTHERS} ` : ""}
          {system ? `${SYSTEM_HOLDS} ${ONLY_IN_SYSTEM}` : NOT_INCLUDED}
        </p>
      </div>
    </Dialog>
  );
}

/** The dialog, made anew each time it opens (every kind ticked), and kept while it closes with its own motion. */
export function ExportDialog() {
  const store = useAppStore();
  const open = useApp((s) => s.exportOpen);
  const [last, setLast] = useState<{ phone: string; turn: number; open: boolean } | null>(null);
  if (open !== null && (last?.open !== true || last.phone !== open))
    setLast({ phone: open, turn: (last?.turn ?? 0) + 1, open: true });
  if (open === null && last?.open === true) setLast({ ...last, open: false });
  if (last === null) return null;
  return (
    <Export
      key={last.turn}
      phone={last.phone}
      open={open !== null}
      onClose={() => {
        store.getState().showExport(null);
      }}
    />
  );
}
