// SPDX-License-Identifier: MPL-2.0
// *Settings › Storage…*: what ngfxe keeps here, by kind, with sizes (the core's answer and, in a browser, what the page
// keeps beside it: `../../model/storage/use.ts`), the start-up cache's *Clear* (nothing of the person's, so not
// asked; its row stays at 0 B once cleared, and says nothing of the person's is lost), what no phone uses
// (*Remove leftovers…*) and *Clear all data…*, each asked first. In a browser: the size used (what ngfxe keeps, never the browser's own count) of the quota, and whether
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
import { formatBytes, formatSize, sumAsShown } from "@ngfxe/ui-kit/format";
import { useOpenerFocus } from "@ngfxe/ui-kit/opener-focus";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";

import { dataHome, host, type DataHome } from "../../core/env";
import type { StorageReport } from "../../core/types";
import { storageView } from "../../model/storage/use";
import { errorText } from "../../shared/lib/text";
import { hostCan } from "../../store/can";
import { useApp, useAppStore, useCore, useWhere } from "../../store/context";
import { DataHomeDialog } from "./DataHomeDialog";

/** The dialog's words. */
export const STORAGE_WORDS = {
  title: "Storage",
  keeps: (onHere: string) => `What ngfxe keeps ${onHere}.`,
  counting: "Counting…",
  kept: "Kept by the browser.",
  mayClear: "The browser may clear it when short of space. Export what you want to keep.",
  clearCache: "Clear",
  clearCacheName: "Clear the start-up cache",
  cacheNote: "Clearing frees this space. Nothing of yours is lost.",
  leftovers: "Leftovers",
  noLeftovers: "None.",
  leftoverNote:
    "Unfinished downloads, files a deleted phone or flash image left, start-up caches of other versions of ngfxe, and empty folders. No phone uses them.",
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
  askClearAll: (onHere: string) =>
    `Every phone instance, flash image, skin and setting of ngfxe ${onHere} is deleted for good. Export what you want to keep first.`,
  askClearDesktop:
    "Every phone instance, flash image, skin and setting in ngfxe's folders on this computer is deleted for good. Export what you want to keep first.",
  clearYes: "Clear all data",
  busy: "Stop the phone to clear all data.",
  cleared: "All data cleared.",
  close: "Close",
} as const;

/** A figure of the dialog's, in tenths whatever its size and in megabytes up to 9,999.9: the rows read against the size
 *  they add up to, in one unit (the quota beside it is the kit's plain size). */
function size(bytes: number): string {
  return formatSize(bytes, { tenths: true });
}

/** How long an opening waits for its figures before it shows itself counting: an answer sooner (the core idle) opens
 *  the dialog with its figures, never a moment of "Counting…" in a dialog a third of its size. */
export const COUNTING_AFTER_MS = 300;

/** The size used as the rows read: what their figures add up to, not their exact sum rounded, which can say a tenth
 *  more or less than the figures shown (the exact count stays in the tooltip). */
function shownUsed(rows: readonly { bytes: number }[]): number {
  return sumAsShown(rows.map((r) => r.bytes));
}

/** `n` leftovers and their size, in words. */
function leftoverWords(files: number, bytes: number): string {
  return `${files} ${files === 1 ? "item" : "items"}, ${size(bytes)}`;
}

export function StorageDialog() {
  const store = useAppStore();
  const core = useCore();
  const open = useApp((s) => s.dialog === "storage");
  // the folders themselves are a computer's: on Android a person sees the phones' alone, in the Files app
  const hostFiles = useApp((s) => hostCan(s, "host_files")) && host() !== "android";
  const { onHere } = useWhere();
  const persisted = useApp((s) => s.info?.persisted ?? null);
  const [report, setReport] = useState<StorageReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [ask, setAsk] = useState<"leftovers" | "clear" | null>(null);
  // the question answered: the keyboard back on what asked it
  const giveBack = useOpenerFocus(ask !== null);
  // the start-up cache cleared while the dialog is open: its row stays, at 0 B
  const [cacheCleared, setCacheCleared] = useState(false);
  const [home, setHome] = useState<DataHome | null>(null);
  const [where, setWhere] = useState(false);
  // the figures of an earlier opening go as it opens again (the dialog stays mounted once opened, and an answer can
  // take seconds while a phone runs): "Counting…" until this opening's answer, never the last one's figures
  const [wasOpen, setWasOpen] = useState(open);
  // shown with its figures, or once they keep it waiting ([`COUNTING_AFTER_MS`])
  const [slow, setSlow] = useState(false);
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) {
      setReport(null);
      setError(null);
      setCacheCleared(false);
      setSlow(false);
    }
  }
  useEffect(() => {
    if (!open) return;
    const t = setTimeout(() => {
      setSlow(true);
    }, COUNTING_AFTER_MS);
    return () => {
      clearTimeout(t);
    };
  }, [open]);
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
    setError(null);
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
  const view = report === null ? null : storageView(report.use, report.browser, cacheCleared ? ["dsp"] : []);
  const stopping = report?.use.busy ?? null;
  const left = report?.use.leftover_files ?? 0;
  return (
    <>
      <Dialog
        open={open && (report !== null || error !== null || slow)}
        onClose={close}
        title={STORAGE_WORDS.title}
        description={STORAGE_WORDS.keeps(onHere)}
        footerStart={
          // the action, and while a phone runs why it waits, beside it at the foot (under it on a phone), where the
          // greyed button is: a body that scrolls on a phone would hide it below the fold
          <>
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
            {stopping !== null ? (
              // a note, in the muted words: between the foot's buttons it would read as one more
              <span className="text-muted-foreground" data-storage-busy="">
                {STORAGE_WORDS.busy}
              </span>
            ) : null}
          </>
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
                    ? `${size(shownUsed(view.rows))} used of ${formatSize(view.quota)}`
                    : `${size(shownUsed(view.rows))} used`}
                </p>
                {report?.browser ? (
                  <p className="text-note text-muted-foreground">
                    {persisted === true ? STORAGE_WORDS.kept : STORAGE_WORDS.mayClear}
                  </p>
                ) : null}
                {/* on a phone the sheet's height is the room: the rows a little closer, so the whole fits above the
                    foot with a phone running (its note there too) */}
                <KeyValueList className="phone:gap-y-2" data-storage-rows="">
                  {view.rows.map((r) =>
                    r.id === "dsp" ? (
                      // the start-up cache: its size, its Clear on the content's edge (no question: nothing of the
                      // person's goes), and that nothing of theirs is lost
                      <KeyValue key={r.id} label={r.label} data-storage-row={r.id} title={formatBytes(r.bytes)}>
                        <span className="flex flex-col gap-0.5">
                          <span className="flex items-baseline justify-between gap-3">
                            <span data-storage-cache-size="">{size(r.bytes)}</span>
                            <Button
                              variant="ghost"
                              size="sm"
                              pull="end"
                              // the size's line keeps the rows' rhythm: the button stands out of it, above and below
                              className="-my-[calc((var(--spacing-control-sm)-var(--text-body--line-height))/2)]"
                              disabled={r.bytes === 0 || busy}
                              aria-label={STORAGE_WORDS.clearCacheName}
                              data-storage-cache-clear=""
                              onClick={() => {
                                run(
                                  () => core.clearCache(),
                                  () => {
                                    setCacheCleared(true);
                                  },
                                );
                              }}
                            >
                              {STORAGE_WORDS.clearCache}
                            </Button>
                          </span>
                          <span className="text-note text-muted-foreground">{STORAGE_WORDS.cacheNote}</span>
                        </span>
                      </KeyValue>
                    ) : (
                      <KeyValue key={r.id} label={r.label} data-storage-row={r.id} title={formatBytes(r.bytes)}>
                        {size(r.bytes)}
                      </KeyValue>
                    ),
                  )}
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
        <AlertDialogContent onCloseAutoFocus={giveBack}>
          <AlertDialogHeader>
            <AlertDialogTitle>{ask === "clear" ? STORAGE_WORDS.askClear : STORAGE_WORDS.askLeftovers}</AlertDialogTitle>
            <AlertDialogDescription>
              {ask === "clear"
                ? hostFiles
                  ? STORAGE_WORDS.askClearDesktop
                  : STORAGE_WORDS.askClearAll(onHere)
                : STORAGE_WORDS.askLeftoversWords(left, size(report?.use.leftovers ?? 0))}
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
                    () => {
                      store.getState().forgetPhones();
                      return core.clearData();
                    },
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
