// SPDX-License-Identifier: MPL-2.0
// The editor's top row: the skin's title and saved version, the breadcrumb (`./Crumbs.tsx`), Undo and Redo, the save
// state, the check's count (which opens the findings' drawer, `./findings.ts`), *Save* (off with its reason until a
// person's own skin has changed with no error; a built-in skin's is *Save a copy…*) and a menu (*Save a copy…*,
// *Export…*, outlines from and to SVG, *Skin details*, *Discard changes*). One line on a wide window, two below 56rem;
// words that come and go keep fixed slots (`Slot`), so nothing moves during an edit.

import {
  ClipboardPasteIcon,
  CopyPlusIcon,
  DownloadIcon,
  EllipsisIcon,
  FileDownIcon,
  InfoIcon,
  KeyboardIcon,
  Redo2Icon,
  RotateCcwIcon,
  Undo2Icon,
} from "lucide-react";
import { useMemo, useState } from "react";

import { Badge } from "@ngfxe/ui-kit/components/badge";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Menu, MenuContent, MenuItem, MenuItemText, MenuSeparator, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { Separator } from "@ngfxe/ui-kit/components/form";
import { StatusDot } from "@ngfxe/ui-kit/components/status";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { savedToWords } from "../../model/files/words";
import { redoable, undoable } from "../../model/skin-edit/history";
import { exportFindings, exportLines } from "../../model/skin-edit/pictures";
import { hostCan } from "../../store/can";
import { useAppStore, useCore } from "../../store/context";
import type { AppStore } from "../../store/store";
import { dashes, errorText } from "../../shared/lib/text";
import { countWords, errorsOf, lineWords } from "./checks";
import { Crumbs } from "./Crumbs";
import { keeperOf } from "./drafts";
import { FINDINGS_LIST } from "./findings";
import { ImportOutlines } from "./ImportOutlines";
import { exportSvg, readSvg } from "./outlinesSvg";
import { copyWhy, saveWhy, unsaved, useSaves } from "./save";
import { SaveCopy } from "./SaveCopy";
import { shortcutsOn } from "./Shortcuts";
import { redoSaid, refuse, say, undoSaid } from "./voice";
import { panelsOverOf } from "./Panels";
import { docNow, useSession, useSessionStore, type Session, type SessionState } from "./session";
import { pictureUrl, viewsOf } from "./shapes";
import { selectNode } from "./structureState";
import { useTarget } from "./target";

/** What *Export…* says where the skin changed since it was saved. */
export const EXPORT_SAVED = "Exports the last saved version, without unsaved changes.";

/** The note under *Export…*: why it is off, or what it exports where the skin changed (null: none). */
interface ExportSay {
  readonly off: boolean;
  readonly say: string | readonly string[] | null;
}

/** A word in a fixed slot: kept while empty (hidden from assistive technology), `width` wide, cut short with its
 *  whole in a tooltip. */
function Slot({
  words,
  width,
  data,
  className,
}: {
  words: string | null;
  width: string;
  data: Readonly<Record<string, string>>;
  className?: string;
}) {
  const shown = words !== null && words !== "";
  const box = (
    <span
      className={cn(
        "truncate text-note whitespace-nowrap text-muted-foreground",
        width,
        shown ? null : "invisible",
        className,
      )}
      aria-hidden={shown ? undefined : true}
      data-skin-slot=""
      {...(shown ? data : {})}
    >
      {shown ? words : "\u00a0"}
    </span>
  );
  return shown ? <Tip tip={words}>{box}</Tip> : box;
}

/** Leaves the editor for Skins or Home, keeping a change as a draft first; a refused keep holds the editor, and the
 *  next leave goes without it. */
export async function leaveEditor(session: Session, store: AppStore, to: "skins" | "home"): Promise<void> {
  const s = session.getState();
  if (!s.leaving) {
    const refused = await keeperOf(session, store).flush();
    if (refused !== null) {
      session.getState().keepRefused(refused, true);
      return;
    }
  }
  const now = session.getState();
  store.getState().closeSkinEditor(unsaved(now) && !now.leaving ? dashes(docNow(now).manifest.title) : undefined);
  if (to === "home") store.getState().goHome();
}

/** Shows the skin's details: its row selected, the properties shown, the focus on the first field. */
function showDetails(session: Session) {
  selectNode(session, { kind: "package" });
  if (document.querySelector('[data-rail="right"]') !== null) panelsOverOf(session).setState({ right: true });
  requestAnimationFrame(() => {
    document.querySelector<HTMLElement>("[data-package-details] input, [data-package-details] textarea")?.focus();
  });
}

/** What *Export…* says now (`ExportSay`). */
function exportSay(s: SessionState): ExportSay {
  const lacking = exportLines(exportFindings(s.saved.doc));
  if (lacking.length > 0) return { off: true, say: lacking };
  return { off: false, say: unsaved(s) ? EXPORT_SAVED : null };
}

/** The note under *Export…*'s title, as plain text (a menu label is a heading, never a reason): a finding a line. */
function exportWhy(say: ExportSay["say"]) {
  if (say === null) return undefined;
  return (
    <span className="flex flex-col gap-1" data-export-why="">
      {(typeof say === "string" ? [say] : say).map((line) => (
        <span key={line}>{line}</span>
      ))}
    </span>
  );
}

/** The top row; `oneLine`: on one line whatever the width (a short window turned on its side, its height the canvas's). */
export function TopRow({ readOnly = false, oneLine = false }: { readOnly?: boolean; oneLine?: boolean }) {
  const finger = useTarget().control;
  const store = useAppStore();
  const act = store.getState;
  const core = useCore();
  const session = useSessionStore();
  const [importing, setImporting] = useState(false);
  const outlined = useSession((s) => s.view.view >= 0 && docNow(s).manifest.looks[s.view.look]?.kind === "picture");
  const behind = useSession((s) => undoable(s.history));
  const ahead = useSession((s) => redoable(s.history));
  const title = useSession((s) => dashes(docNow(s).manifest.title));
  const checked = useSession((s) => s.checked?.result ?? null);
  // the check settled: the one shown is the document's as it is now (asked once a change has rested, `./checks.ts`), or
  // none comes while a press of the canvas is under way
  const checkSettled = useSession((s) => s.gesture || (s.checked !== null && s.checked.doc === docNow(s)));
  const failed = useSession((s) => s.checkFailed);
  const findingsOpen = useSession((s) => s.findingsOpen);
  const toFix = checked === null ? 0 : errorsOf(checked);
  const version = useSession((s) => s.saved.version);
  const changed = useSession(unsaved);
  // the change kept as a draft: the document as it is now is the draft the core keeps
  const kept = useSession((s) => s.kept !== null && s.kept === docNow(s));
  // one value per selector: a new object each time would render without end
  const saveOn = useSession((s) => saveWhy(s).on);
  const saveWords = useSession((s) => saveWhy(s).why);
  const copyOff = useSession(copyWhy);
  const { save } = useSaves();
  const copying = useSession((s) => s.copying);
  const builtIn = useSession((s) => s.pkg.built_in);
  // what Export… exports, the package as it was last saved, followed as one text
  const exportText = useSession((s) => JSON.stringify(exportSay(s)));
  const exportOf = useMemo(() => JSON.parse(exportText) as ExportSay, [exportText]);
  // the check's notes: the dot's warning where any waits
  const notes = checked === null ? 0 : checked.findings.length - toFix;
  const tone = failed !== null || toFix > 0 ? "error" : notes > 0 ? "warn" : "quiet";
  return (
    // one line on a wide window, two below 56rem (unless `oneLine`)
    <div
      className={cn(
        "grid shrink-0 grid-cols-[minmax(0,max-content)_auto_minmax(0,1fr)_max-content] items-center gap-x-1.5 gap-y-1 border-b border-border bg-card px-3 py-1",
        !oneLine && "@max-[56rem]/page:grid-cols-[minmax(0,1fr)_max-content]",
      )}
      data-skin-top-row=""
    >
      <div className="col-start-1 row-start-1 flex min-w-0 items-center gap-x-2" data-skin-package-row="">
        <Tip tip={title}>
          <span className="min-w-0 truncate text-body font-medium" data-skin-title="">
            {title}
          </span>
        </Tip>
        {builtIn ? (
          <Badge variant="outline" className="shrink-0" data-skin-built-in="">
            Built in
          </Badge>
        ) : null}
        {/* the saved version, where the row has room (the skin's details say it too) */}
        {readOnly ? null : (
          <span
            className="shrink-0 text-note whitespace-nowrap text-muted-foreground @max-[72rem]/page:hidden"
            data-skin-version=""
          >
            {`Version ${String(version)}`}
          </span>
        )}
      </div>
      <div
        className={cn(
          "col-start-2 row-start-1 flex min-w-0 items-center gap-1.5",
          !oneLine && "@max-[56rem]/page:col-span-full @max-[56rem]/page:col-start-1 @max-[56rem]/page:row-start-2",
        )}
        data-skin-views=""
      >
        <span className={cn("contents", !oneLine && "@max-[56rem]/page:hidden")}>
          <Separator length="short" orientation="vertical" />
        </span>
        <Crumbs readOnly={readOnly} />
      </div>
      <div
        className={cn(
          "col-start-4 row-start-1 flex items-center justify-end gap-x-1.5",
          !oneLine && "@max-[56rem]/page:col-start-2",
        )}
        data-skin-actions=""
      >
        {readOnly ? (
          <Badge variant="outline" data-read-only="">
            Read-only
          </Badge>
        ) : (
          <>
            {/* the save state, in one place at every width, beside Undo and Redo */}
            <Slot
              words={changed ? (kept ? "Draft kept" : "Unsaved changes") : null}
              width="w-30 shrink-0 text-right"
              data={{ "data-skin-unsaved": "", "data-save-state": kept ? "kept" : "unsaved" }}
            />
            <Tip tip={behind === undefined ? "Nothing to undo" : `Undo: ${behind.label}`} note="Ctrl+Z">
              <Button
                className={finger}
                variant="ghost"
                size="icon-sm"
                aria-label="Undo"
                data-step={behind?.label ?? ""}
                aria-disabled={behind === undefined}
                onClick={() => {
                  undoSaid(session);
                }}
              >
                <Undo2Icon />
              </Button>
            </Tip>
            <Tip tip={ahead === undefined ? "Nothing to redo" : `Redo: ${ahead.label}`} note="Ctrl+Shift+Z">
              <Button
                className={finger}
                variant="ghost"
                size="icon-sm"
                aria-label="Redo"
                data-step={ahead?.label ?? ""}
                aria-disabled={ahead === undefined}
                onClick={() => {
                  redoSaid(session);
                }}
              >
                <Redo2Icon />
              </Button>
            </Tip>
            <Tip tip={lineWords(checked, failed)}>
              <Button
                variant="ghost"
                size="xs"
                aria-expanded={findingsOpen}
                aria-controls={findingsOpen ? FINDINGS_LIST : undefined}
                data-skin-checks=""
                data-checked={checked === null && failed === null ? undefined : ""}
                data-check-settled={checkSettled || failed !== null ? "" : undefined}
                data-tone={tone}
                className={cn("w-30 justify-start", finger)}
                onClick={() => {
                  session.getState().showFindings(!findingsOpen);
                }}
              >
                <StatusDot tone={tone} />
                <span className="min-w-0 truncate">{countWords(checked, failed)}</span>
              </Button>
            </Tip>
            {saveOn ? null : (
              <span id="ngfxe-skin-save-why" className="sr-only">
                {saveWords}
              </span>
            )}
            <Tip tip={saveOn ? (builtIn ? "Save a copy" : "Save") : saveWords} note="Ctrl+S">
              <Button
                className={finger}
                size="sm"
                aria-disabled={!saveOn}
                aria-describedby={saveOn ? undefined : "ngfxe-skin-save-why"}
                aria-keyshortcuts="Control+S Meta+S"
                onClick={() => {
                  if (!builtIn) void save();
                  else if (saveOn) session.getState().askCopy(true);
                }}
              >
                {builtIn ? "Save a copy…" : "Save"}
              </Button>
            </Tip>
            <Menu>
              <MenuTrigger>
                <Button className={finger} variant="ghost" size="icon-sm" aria-label="More for this skin">
                  <EllipsisIcon />
                </Button>
              </MenuTrigger>
              <MenuContent title={title} align="end">
                {/* a built-in skin's Save a copy… is its main button: not repeated here */}
                {builtIn ? null : (
                  <MenuItem
                    disabled={copyOff !== null}
                    onSelect={() => {
                      session.getState().askCopy(true);
                    }}
                  >
                    <CopyPlusIcon aria-hidden="true" />
                    <MenuItemText title="Save a copy…" note={copyOff ?? undefined} />
                  </MenuItem>
                )}
                <MenuItem
                  disabled={exportOf.off}
                  onSelect={() => {
                    act().exportSkin(session.getState().pkg);
                  }}
                >
                  <DownloadIcon aria-hidden="true" />
                  <MenuItemText title="Export…" note={exportWhy(exportOf.say)} />
                </MenuItem>
                <MenuSeparator />
                <MenuItem
                  disabled={!outlined}
                  onSelect={() => {
                    setImporting(true);
                  }}
                >
                  <ClipboardPasteIcon aria-hidden="true" />
                  Import outlines from SVG…
                </MenuItem>
                <MenuItem
                  disabled={!outlined}
                  onSelect={() => {
                    const st = session.getState();
                    // where the host has its own save dialog, it asks where and the line says where the file went
                    const asks = hostCan(act(), "host_dialogs");
                    exportSvg(core, docNow(st), st.view, st.pictureSizes, asks).then(
                      ({ notes, to }) => {
                        // the dialog cancelled: nothing saved, nothing to say
                        if (to === null) return;
                        const done = to === undefined ? "Outlines exported" : savedToWords(to);
                        const words = notes.length === 0 ? done : `${done}; ${notes.join("; ")}`;
                        // where the host's dialog put it, in sight as a save's toast (a browser shows its own
                        // download)
                        if (to === undefined) say(session, words);
                        else act().saidSaved(words);
                      },
                      (e: unknown) => {
                        refuse(session, errorText(e));
                      },
                    );
                  }}
                >
                  <FileDownIcon aria-hidden="true" />
                  Export outlines as SVG…
                </MenuItem>
                <MenuSeparator />
                <MenuItem
                  onSelect={() => {
                    showDetails(session);
                  }}
                >
                  <InfoIcon aria-hidden="true" />
                  Skin details
                </MenuItem>
                <MenuItem
                  onSelect={() => {
                    shortcutsOn.setState({ open: true });
                  }}
                >
                  <KeyboardIcon aria-hidden="true" />
                  Keyboard shortcuts…
                </MenuItem>
                {/* only once something changed: nothing to discard before */}
                {changed ? (
                  <>
                    <MenuSeparator />
                    <MenuItem
                      onSelect={() => {
                        session.getState().discardChanges();
                      }}
                    >
                      <RotateCcwIcon aria-hidden="true" />
                      Discard changes
                    </MenuItem>
                  </>
                ) : null}
              </MenuContent>
            </Menu>
            {importing ? (
              <ImportOutlines
                doc={docNow(session.getState())}
                view={session.getState().view}
                picture={(() => {
                  const st = session.getState();
                  const v = viewsOf(docNow(st).manifest, st.view.look)[st.view.view];
                  return v === undefined ? null : (pictureUrl(docNow(st), st.pictures, v.picture.file) ?? null);
                })()}
                read={(svg) => {
                  const st = session.getState();
                  return readSvg(core, docNow(st), st.view, st.pictureSizes, svg);
                }}
                onImport={(next) => {
                  const st = session.getState();
                  st.change(next, { label: "import outlines from SVG" });
                  st.endGesture();
                  say(session, "Outlines imported");
                }}
                onClose={() => {
                  setImporting(false);
                }}
              />
            ) : null}
            <SaveCopy
              open={copying}
              onClose={() => {
                session.getState().askCopy(false);
              }}
            />
          </>
        )}
      </div>
    </div>
  );
}
