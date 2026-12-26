// SPDX-License-Identifier: MPL-2.0
// A phone's snapshots, newest first, a row each in the kit's action list: its name (else its time), its time where the
// name is not already that, its size and DSP; its action (Restore on the running phone, Start from it on Home) and its
// ⋯ with *Rename…* (in place), *Export flash image…* (the phone's memory as it was then) and *Delete…* (asked first). Shown by Home's Snapshots sheet and the running phone's
// Snapshots section. With none: on the running phone a line on how to save one; on Home an empty state that starts the
// phone.

import {
  CheckIcon,
  CpuIcon,
  EllipsisIcon,
  HistoryIcon,
  PencilIcon,
  PlayIcon,
  SaveIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@ngfxe/ui-kit/components/empty";
import { Input } from "@ngfxe/ui-kit/components/form";
import { ActionList, ActionRow, RowIconButton, RowWords } from "@ngfxe/ui-kit/components/list";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import type { SnapshotInfo } from "../../core/types";
import { exportImageWords } from "../../store/can";
import { useApp, useAppStore } from "../../store/context";
import { cardOf } from "../../store/phones";
import { whyNot } from "../../model/library/families";
import { moment, snapshotName } from "../../model/library/words";

const NONE: SnapshotInfo[] = [];

/** The rename field, in place of the row's words. */
function RenameField({
  value,
  onChange,
  onDone,
}: {
  value: string;
  onChange: (v: string) => void;
  onDone: (save: boolean) => void;
}) {
  return (
    <form
      className="flex items-center gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        onDone(true);
      }}
    >
      <Input
        size="sm"
        autoFocus
        aria-label="The snapshot's name"
        maxLength={80}
        value={value}
        onChange={(e) => {
          onChange(e.target.value);
        }}
      />
      <Button type="submit" size="icon-sm" variant="ghost" aria-label="Save the name">
        <CheckIcon />
      </Button>
      <Button
        type="button"
        size="icon-sm"
        variant="ghost"
        aria-label="Cancel renaming"
        onClick={() => {
          onDone(false);
        }}
      >
        <XIcon />
      </Button>
    </form>
  );
}

function Row({ phone, s, running }: { phone: string; s: SnapshotInfo; running: boolean }) {
  const store = useAppStore();
  const [editing, setEditing] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  // Delete… kept: the keyboard back on the row's menu button (`useOpenerFocus`)
  const giveBack = useOpenerFocus(deleting);
  // Rename… chosen: the closing menu leaves the keyboard in the field, not on its trigger
  const renaming = useRef(false);
  const name = snapshotName(s);
  const act = store.getState;
  const exportWords = useApp(exportImageWords);
  // the time where it is known and the name is not already it (the rewind capture has its own words)
  const timed = (s.name !== "" || s.rewind) && s.taken > 0;
  const size = <span title={formatBytes(s.size)}>{formatSize(s.size)}</span>;
  return (
    <ActionRow
      aria-label={name}
      data-snapshot={s.file}
      info={
        editing === null ? (
          <RowWords
            title={<span title={s.file}>{name}</span>}
            tag={
              <Badge variant="outline" size="note" title={s.lle ? "Taken with LLE" : "Taken with HLE"}>
                <CpuIcon /> {s.lle ? "LLE DSP" : "HLE DSP"}
              </Badge>
            }
            meta={timed ? [moment(s.taken), size] : [size]}
          />
        ) : (
          <RenameField
            value={editing}
            onChange={setEditing}
            onDone={(save) => {
              if (save) act().renameSnapshot(phone, s.file, editing);
              setEditing(null);
            }}
          />
        )
      }
      action={
        running ? (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              act().restoreSnapshot(s.file);
            }}
          >
            <HistoryIcon /> Restore
          </Button>
        ) : (
          <Button
            variant="outline"
            size="sm"
            aria-label={`Start from ${name}`}
            onClick={() => {
              act().openSheet(null);
              void act().startPhone(phone, { snapshot: s.file });
            }}
          >
            <PlayIcon /> Start from it
          </Button>
        )
      }
      icons={
        <Menu>
          <MenuTrigger>
            <RowIconButton label={`Actions for ${name}`}>
              <EllipsisIcon />
            </RowIconButton>
          </MenuTrigger>
          <MenuContent
            align="end"
            title={name}
            onCloseAutoFocus={(e) => {
              if (!renaming.current) return;
              renaming.current = false;
              e.preventDefault();
            }}
          >
            {/* the rewind capture keeps its own words */}
            {s.rewind ? null : (
              <MenuItem
                onSelect={() => {
                  renaming.current = true;
                  setEditing(s.name);
                }}
              >
                <PencilIcon /> Rename…
              </MenuItem>
            )}
            <MenuItem
              item="export-image"
              onSelect={() => {
                void act().exportSnapshotImage(phone, s);
              }}
            >
              <SaveIcon /> {exportWords}
            </MenuItem>
            <MenuItem
              variant="destructive"
              onSelect={() => {
                setDeleting(true);
              }}
            >
              <Trash2Icon /> Delete…
            </MenuItem>
          </MenuContent>
        </Menu>
      }
    >
      <AlertDialog open={deleting} onOpenChange={setDeleting}>
        <AlertDialogContent onCloseAutoFocus={giveBack}>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this snapshot?</AlertDialogTitle>
            <AlertDialogDescription>
              <strong className="font-strong break-words text-foreground">{name}</strong>
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                act().deleteSnapshot(phone, s.file);
              }}
            >
              Delete it
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </ActionRow>
  );
}

/** A stopped phone's sheet with no snapshot: what one is and where it is made, and Start. */
function NoneYet({ phone }: { phone: string }) {
  const store = useAppStore();
  const card = useApp((s) => cardOf(s, phone));
  const starts = useApp((s) => card !== undefined && whyNot(card, s) === null);
  const act = store.getState;
  return (
    <Empty data-empty="snapshots">
      <EmptyHeader>
        <EmptyMedia>
          <HistoryIcon />
        </EmptyMedia>
        <EmptyTitle>No snapshots yet</EmptyTitle>
        <EmptyDescription>Snapshots are saved from a running phone&apos;s Snapshots section.</EmptyDescription>
      </EmptyHeader>
      {card !== undefined && starts ? (
        <EmptyContent>
          <Button
            variant="outline"
            onClick={() => {
              act().openSheet(null);
              void act().startPhone(phone);
            }}
          >
            <PlayIcon /> Start {card.name}
          </Button>
        </EmptyContent>
      ) : null}
    </Empty>
  );
}

/** A phone's snapshots (`running`: the running phone's, restored in place); `without`: a file shown elsewhere. */
export function SnapshotList({ phone, running, without }: { phone: string; running: boolean; without?: string }) {
  const store = useAppStore();
  const all = useApp((s) => s.snapshotsOf[phone] ?? NONE);
  const list = without === undefined ? all : all.filter((s) => s.file !== without);
  const known = useApp((s) => phone in s.snapshotsOf);
  useEffect(() => {
    void store.getState().listSnapshots(phone);
  }, [store, phone]);
  if (!known) return <p className="text-body text-muted-foreground">Loading…</p>;
  if (list.length === 0)
    return running ? (
      <Empty variant="row" data-empty="snapshots">
        No snapshots yet. Save one above.
      </Empty>
    ) : (
      <NoneYet phone={phone} />
    );
  return (
    <ActionList aria-label="Snapshots">
      {list.map((s) => (
        <Row key={s.file} phone={phone} s={s} running={running} />
      ))}
    </ActionList>
  );
}
