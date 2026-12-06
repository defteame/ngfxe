// SPDX-License-Identifier: MPL-2.0
// *Settings › Storage…*: what ngfxe keeps here, by kind, with sizes (the core's answer and, in a browser, what the page
// keeps beside it: `../../model/storage/use.ts`), what no phone uses (*Remove leftovers…*) and *Clear all data…*, each
// asked first. In a browser: the size used (what ngfxe keeps, never the browser's own count) of the quota, and whether
// the browser keeps it. In the desktop app: the folders, *Open folder*, and for a portable copy where it keeps its data
// (`./DataHomeDialog.tsx`). Read when it opens and after each action;
// *Clear all data* loads the page again. Mounted once opened (`App.tsx`).

import { useEffect, useState } from "react";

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
import { Button } from "@ngfxe/ui-kit/components/button";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { PathLine } from "@ngfxe/ui-kit/components/path-line";
import { SectionHead } from "@ngfxe/ui-kit/components/section-label";
import { formatBytes, formatSize } from "@ngfxe/ui-kit/format";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { dataHome, type DataHome } from "../../core/env";
import type { StorageReport } from "../../core/types";
import { storageView } from "../../model/storage/use";
import { errorText } from "../../shared/lib/text";
import { hostCan } from "../../store/can";
import { useApp, useAppStore, useCore } from "../../store/context";
import { DataHomeDialog } from "./DataHomeDialog";

/** The dialog's words. */
export const STORAGE_WORDS = {
  title: "Storage",
  browser: "What ngfxe keeps in this browser.",
  desktop: "What ngfxe keeps on this computer.",
  counting: "Counting…",
  kept: "Kept by the browser.",
  mayClear: "The browser may clear it when short of space. Export what you want to keep.",
  leftovers: "Leftovers",
  noLeftovers: "None.",
  leftoverNote:
    "Unfinished downloads, files a deleted phone or flash image left, and empty folders. No phone uses them.",
  removeLeftovers: "Remove leftovers…",
  askLeftovers: "Remove leftovers?",
  askLeftoversWords: (files: number, size: string) =>
    files === 1
      ? `1 item (${size}) goes. No phone uses it.`
      : `${String(files)} items (${size}) go. No phone uses them.`,
  remove: "Remove",
  folders: "Kept in",
  openFolder: "Open folder",
  where: "Change where…",
  clear: "Clear all data…",
  askClear: "Clear all data?",
  askClearBrowser:
    "Every phone instance, flash image, skin and setting of ngfxe in this browser is deleted for good. Export what you want to keep first.",
  askClearDesktop:
    "Every phone instance, flash image, skin and setting in ngfxe's folders on this computer is deleted for good. Export what you want to keep first.",
  clearYes: "Clear all data",
  busy: "Stop the phone to clear all data.",
  cleared: "All data cleared.",
  close: "Close",
} as const;

/** `n` leftovers and their size, in words. */
function leftoverWords(files: number, bytes: number): string {
  return `${files} ${files === 1 ? "item" : "items"}, ${formatSize(bytes)}`;
}

export function StorageDialog() {
  const store = useAppStore();
  const core = useCore();
  const open = useApp((s) => s.dialog === "storage");
  const hostFiles = useApp((s) => hostCan(s, "host_files"));
  const persisted = useApp((s) => s.info?.persisted ?? null);
  const [report, setReport] = useState<StorageReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [ask, setAsk] = useState<"leftovers" | "clear" | null>(null);
  const [home, setHome] = useState<DataHome | null>(null);
  const [where, setWhere] = useState(false);
  const close = () => {
    store.getState().closeDialog();
  };
  // read as it opens, and the desktop's data folder with it
  useEffect(() => {
    if (!open) return;
    let live = true;
    core.storage().then(
      (r) => {
        if (!live) return;
        setReport(r);
        setError(null);
      },
      (e: unknown) => {
        if (live) setError(errorText(e));
      },
    );
    void dataHome().then((h) => {
      if (live) setHome(h);
    });
    return () => {
      live = false;
    };
  }, [open, core]);
  /** An action's answer taken (its new figures), or its failure said. */
  const run = (act: () => Promise<StorageReport>, after?: (r: StorageReport) => void) => {
    setBusy(true);
    setAsk(null);
    act().then(
      (r) => {
        setBusy(false);
        setReport(r);
        after?.(r);
      },
      (e: unknown) => {
        setBusy(false);
        setError(errorText(e));
      },
    );
  };
  const view = report === null ? null : storageView(report.use, report.browser);
  const stopping = report?.use.busy ?? null;
  const left = report?.use.leftover_files ?? 0;
  return (
    <>
      <Dialog
        open={open}
        onClose={close}
        title={STORAGE_WORDS.title}
        description={hostFiles ? STORAGE_WORDS.desktop : STORAGE_WORDS.browser}
        footerStart={
          <Button
            variant="destructive-soft"
            disabled={report === null || busy || stopping !== null}
            title={stopping ?? undefined}
            data-storage-clear=""
            onClick={() => {
              setAsk("clear");
            }}
          >
            {STORAGE_WORDS.clear}
          </Button>
        }
        footer={
          // the dismiss, as every dialog's Close is: Storage has no primary action of its own
          <Button variant="outline" onClick={close}>
            {STORAGE_WORDS.close}
          </Button>
        }
      >
        <div className="@container flex flex-col gap-5" data-storage-dialog="" aria-busy={view === null || busy}>
          {view === null ? (
            <p className="flex items-center gap-2 text-muted-foreground">
              {error === null ? <Spinner size="note" /> : null}
              {error ?? STORAGE_WORDS.counting}
            </p>
          ) : (
            <>
              <section className="flex flex-col gap-2" aria-label={STORAGE_WORDS.title}>
                <p className="text-body tabular-nums" data-storage-used={view.used} title={formatBytes(view.used)}>
                  {view.quota !== null && view.quota > 0
                    ? `${formatSize(view.used)} used of ${formatSize(view.quota)}`
                    : `${formatSize(view.used)} used`}
                </p>
                {report?.browser ? (
                  <p className="text-note text-muted-foreground">
                    {persisted === true ? STORAGE_WORDS.kept : STORAGE_WORDS.mayClear}
                  </p>
                ) : null}
                <KeyValueList data-storage-rows="">
                  {view.rows.map((r) => (
                    <KeyValue key={r.id} label={r.label} data-storage-row={r.id} title={formatBytes(r.bytes)}>
                      {formatSize(r.bytes)}
                    </KeyValue>
                  ))}
                </KeyValueList>
              </section>
              <section className="flex flex-col gap-1" aria-label={STORAGE_WORDS.leftovers}>
                <SectionHead
                  actions={
                    // a section head's action: a ghost on the content's edge
                    <Button
                      variant="ghost"
                      size="sm"
                      pull="end"
                      disabled={left === 0 || busy}
                      data-storage-leftovers=""
                      onClick={() => {
                        setAsk("leftovers");
                      }}
                    >
                      {STORAGE_WORDS.removeLeftovers}
                    </Button>
                  }
                >
                  {STORAGE_WORDS.leftovers}
                </SectionHead>
                <p className="text-body tabular-nums" data-storage-left={left}>
                  {left === 0 ? STORAGE_WORDS.noLeftovers : leftoverWords(left, report?.use.leftovers ?? 0)}
                </p>
                <p className="text-note text-muted-foreground">{STORAGE_WORDS.leftoverNote}</p>
              </section>
              {hostFiles && report !== null && report.use.folders.length > 0 ? (
                <section className="flex flex-col gap-1" aria-label={STORAGE_WORDS.folders}>
                  <SectionHead
                    actions={
                      <>
                        {home?.portable === true ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => {
                              setWhere(true);
                            }}
                          >
                            {STORAGE_WORDS.where}
                          </Button>
                        ) : null}
                        <Button
                          variant="ghost"
                          size="sm"
                          pull="end"
                          data-storage-open=""
                          onClick={() => {
                            core.openFolder?.("data:");
                          }}
                        >
                          {STORAGE_WORDS.openFolder}
                        </Button>
                      </>
                    }
                  >
                    {STORAGE_WORDS.folders}
                  </SectionHead>
                  {report.use.folders.map((f) => (
                    <PathLine key={f} path={f} />
                  ))}
                </section>
              ) : null}
              {stopping !== null ? (
                <p className="text-note text-muted-foreground" data-storage-busy="">
                  {STORAGE_WORDS.busy}
                </p>
              ) : null}
              {error !== null ? (
                <p className="text-destructive" role="alert">
                  {error}
                </p>
              ) : null}
            </>
          )}
        </div>
      </Dialog>
      <AlertDialog
        open={ask !== null}
        onOpenChange={(o) => {
          if (!o) setAsk(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{ask === "clear" ? STORAGE_WORDS.askClear : STORAGE_WORDS.askLeftovers}</AlertDialogTitle>
            <AlertDialogDescription>
              {ask === "clear"
                ? hostFiles
                  ? STORAGE_WORDS.askClearDesktop
                  : STORAGE_WORDS.askClearBrowser
                : STORAGE_WORDS.askLeftoversWords(left, formatSize(report?.use.leftovers ?? 0))}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              data-storage-yes={ask ?? ""}
              onClick={() => {
                if (ask === "clear")
                  run(
                    () => core.clearData(),
                    (r) => {
                      if (r.use.busy != null) return;
                      if (r.reload === true) window.location.reload();
                      else store.getState().say(STORAGE_WORDS.cleared);
                    },
                  );
                else run(() => core.removeLeftovers());
              }}
            >
              {ask === "clear" ? STORAGE_WORDS.clearYes : STORAGE_WORDS.remove}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      {where && home !== null ? (
        <DataHomeDialog
          open={true}
          onClose={() => {
            setWhere(false);
          }}
          home={home}
          onChanged={setHome}
        />
      ) : null}
    </>
  );
}
