// SPDX-License-Identifier: MPL-2.0
// Saved phone instances, a row each in the kit's action list: thumbnail, name (*Fresh* where it never ran), a muted
// line of facts (model · firmware · DSP · snapshots · last used), Start, and its menu (Configure…, Snapshots…, Export
// all content… and Phone content… where its files can be read, Rename…, Duplicate phone instance…, Export phone instance,
// Open folder, Reset to factory state…, Delete phone instance…). One that cannot start says why on its own line instead
// of Start. Each row is a list item named by the instance's name.

import type { ReactNode } from "react";
import {
  CopyIcon,
  DownloadIcon,
  EllipsisIcon,
  FolderDownIcon,
  FolderIcon,
  FolderSearchIcon,
  HistoryIcon,
  PencilIcon,
  PlayIcon,
  RotateCcwIcon,
  SettingsIcon,
  Trash2Icon,
  TriangleAlertIcon,
} from "lucide-react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { ActionList, ActionRow, LIST_ROW_LINE, List, RowIconButton, RowWords } from "@ngfxe/ui-kit/components/list";
import { Menu, MenuContent, MenuItem, MenuItemText, MenuSeparator, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { Skeleton, Spinner } from "@ngfxe/ui-kit/components/form";
import { cn } from "@ngfxe/ui-kit/utils";
import type { PhoneCard } from "../../core/types";
import { ModelPicture } from "./ModelPicture";
import { PhoneThumb } from "./PhoneThumb";
import { cardFiles, hostCan } from "../../store/can";
import { useApp, useAppStore, useCan } from "../../store/context";
import { panelOf } from "../../store/store";
import { phoneFirmware, phoneSkin } from "../../store/phones";
import { CARD_TITLE, EXPORT_ALL, EXPORT_INSTANCE, FILES_TITLE } from "../../model/files/words";
import { MemoryCardIcon } from "../../shared/picture/cardIcon";
import { elsewhere, isEarly, whyNot } from "../../model/library/families";
import { modelName, modelSkin, notOffered, notYet } from "../../model/library/models";
import { count } from "../../model/library/words";
import { dspWord, lastUsed } from "../../model/library/cardWords";

/** The thumbnail's height in a row, CSS pixels. */
const THUMB = 44;

function PhoneMenu({ p }: { p: PhoneCard }) {
  const store = useAppStore();
  const exports = useCan("export");
  const hostFiles = useApp((s) => hostCan(s, "host_files"));
  const files = useApp((s) => cardFiles(s, p));
  // a model still being brought up whose content is not shown yet says so
  const notShown = useApp(
    (s) => !cardFiles(s, p) && hostCan(s, "phone_files") && isEarly(p.product) && !elsewhere(p, s) && p.why === null,
  );
  const act = store.getState;
  return (
    <Menu>
      <MenuTrigger>
        <RowIconButton label={`Actions for ${p.name}`}>
          <EllipsisIcon />
        </RowIconButton>
      </MenuTrigger>
      <MenuContent align="end" title={p.name}>
        <MenuItem
          onSelect={() => {
            act().select(p.key);
            act().openSheet({ kind: "configure", key: p.key });
          }}
        >
          <SettingsIcon /> Configure…
        </MenuItem>
        <MenuItem
          onSelect={() => {
            act().openSheet({ kind: "snapshots", key: p.key });
          }}
        >
          <HistoryIcon /> Snapshots…
        </MenuItem>
        {files ? (
          <>
            <MenuSeparator />
            <MenuItem
              onSelect={() => {
                act().showExport(p.key);
              }}
            >
              <FolderDownIcon /> {EXPORT_ALL}
            </MenuItem>
            <MenuItem
              onSelect={() => {
                act().showFiles(p.key);
              }}
            >
              <FolderIcon /> {FILES_TITLE}…
            </MenuItem>
          </>
        ) : notShown ? (
          <>
            <MenuSeparator />
            <MenuItem disabled>
              <FolderIcon />
              <MenuItemText title={`${FILES_TITLE}…`} note={notYet(modelName(p.model, p.product))} />
            </MenuItem>
          </>
        ) : null}
        {p.card_slot === undefined ? null : (
          <MenuItem
            data-memory-card-item=""
            onSelect={() => {
              act().showCard(p.key);
            }}
          >
            <MemoryCardIcon /> {CARD_TITLE}…
          </MenuItem>
        )}
        <MenuSeparator />
        <MenuItem
          onSelect={() => {
            act().openAsk({ kind: "rename", key: p.key });
          }}
        >
          <PencilIcon /> Rename…
        </MenuItem>
        <MenuItem
          onSelect={() => {
            act().openAsk({ kind: "duplicate", key: p.key });
          }}
        >
          <CopyIcon /> Duplicate phone instance…
        </MenuItem>
        {exports ? (
          <MenuItem
            onSelect={() => {
              act().showInstance(p.key);
            }}
          >
            <DownloadIcon /> {EXPORT_INSTANCE}…
          </MenuItem>
        ) : null}
        {hostFiles ? (
          <MenuItem
            onSelect={() => {
              act().openFolder(p.key);
            }}
          >
            <FolderSearchIcon /> Open folder
          </MenuItem>
        ) : null}
        <MenuSeparator />
        {/* nothing to reset on a phone that never ran; one whose image is gone says so */}
        {p.memory ? (
          <MenuItem
            disabled={p.image === null}
            onSelect={() => {
              act().openAsk({ kind: "reset", key: p.key });
            }}
          >
            <RotateCcwIcon />
            <MenuItemText
              title="Reset to factory state…"
              note={p.image === null ? "Its flash image was removed" : undefined}
            />
          </MenuItem>
        ) : null}
        <MenuItem
          variant="destructive"
          onSelect={() => {
            act().openAsk({ kind: "delete", key: p.key });
          }}
        >
          <Trash2Icon /> Delete phone instance…
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}

function Row({ p }: { p: PhoneCard }) {
  const store = useAppStore();
  const panel = useApp((s) => panelOf(s.library, p.key));
  // the look it last chose, as it starts with it
  const skin = useApp((s) => phoneSkin(s, p.key));
  const waiting = useApp((s) => s.waiting !== null && s.selected === p.key);
  const busy = useApp((s) => s.dspBusy);
  // stopped to be deleted (*Stop and delete this phone instance*): said, nothing offered meanwhile
  const removing = useApp((s) => s.removing === p.key);
  // the firmware as the factory's table names its build (one spelling on every page)
  const firmware = useApp((s) => phoneFirmware(s, p));
  const why = useApp((s) => whyNot(p, s));
  const held = useApp((s) => notOffered(s.support, p.product));
  // the model's own picture where only another module reads the phone (`elsewhere`) and it chose no look of its own
  const pictured = useApp((s) =>
    elsewhere(p, s) && phoneSkin(s, p.key) === "" ? modelSkin(s.support, p.product) : "",
  );
  // a firmware nobody here has read is left out
  const known = p.product === "" || firmware !== "?" ? [p.model, firmware] : [p.model];
  const facts = [...known, dspWord(p), count(p.snapshots, "snapshot"), lastUsed(p)];
  let action: ReactNode = null;
  if (removing)
    action = (
      <p className="flex items-center gap-1.5 text-note text-muted-foreground" role="status" data-removing="">
        <Spinner /> Deleting…
      </p>
    );
  else if (why === null)
    action = (
      <Button
        variant="outline"
        size="sm"
        disabled={busy}
        loading={waiting}
        aria-label={`Start ${p.name}`}
        onClick={() => {
          if (!waiting) void store.getState().startPhone(p.key);
        }}
      >
        <PlayIcon /> Start
      </Button>
    );
  return (
    <ActionRow
      aria-label={p.name}
      data-phone={p.key}
      lead={
        pictured === "" ? (
          <PhoneThumb panel={panel} skin={skin} ok={why === null} size={THUMB} />
        ) : (
          <ModelPicture skin={pictured} product={p.product} size={THUMB} />
        )
      }
      info={
        <div
          className="flex min-w-0 flex-col gap-0.5"
          title={`${p.name}\n${[p.model, p.revision, ...known.slice(1), dspWord(p)].filter((x) => x !== "").join(" · ")}`}
        >
          <RowWords
            title={p.name}
            tag={
              !p.memory && why === null ? (
                <Badge variant="outline" title="Never run yet">
                  Fresh
                </Badge>
              ) : undefined
            }
            meta={facts}
          />
          {why !== null ? (
            <p className="flex items-start gap-1.5 text-note text-destructive" role="note">
              <TriangleAlertIcon className="mt-0.5 size-icon-xs shrink-0" aria-hidden="true" />
              {held ? why : `Cannot start: ${why}`}
            </p>
          ) : null}
        </div>
      }
      action={action}
      icons={removing ? null : <PhoneMenu p={p} />}
    />
  );
}

/** A list of instance rows (`label` names it), or `empty` when there are none; placeholders while the library is first
 *  read. */
export function PhoneList({ phones, label, empty }: { phones: readonly PhoneCard[]; label: string; empty: ReactNode }) {
  const busy = useApp((s) => s.scanning && (s.library?.phones.length ?? 0) === 0);
  if (busy) {
    return (
      // the list's frame and its rows' height (a thumbnail, two lines), their lines grey
      <List aria-busy="true">
        {[0, 1].map((i) => (
          <div key={i} className={cn("flex items-center gap-3 px-row-x py-2.5", LIST_ROW_LINE)}>
            <Skeleton className="h-11 w-6.5 shrink-0" />
            <div className="flex flex-1 flex-col gap-1.5">
              <Skeleton className="h-3.5 w-40" />
              <Skeleton className="h-3 w-64 max-w-full" />
            </div>
          </div>
        ))}
      </List>
    );
  }
  if (phones.length === 0) return empty;
  return (
    <ActionList lead aria-label={label} data-phones="">
      {phones.map((p) => (
        <Row key={p.key} p={p} />
      ))}
    </ActionList>
  );
}
