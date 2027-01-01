// SPDX-License-Identifier: MPL-2.0
// The skin editor, opened from the Skins page: the top row (`./TopRow.tsx`), the Structure panel (`./Structure.tsx`),
// the canvas (`./Canvas.tsx`), the properties (`./Properties.tsx`) and a status line. The skin opens through the store
// (`./open.ts`) into a session (`./session.ts`) that lives as long as the editor; its draft (`./drafts.ts`) is held by
// one tab at a time and offered on open. Read-only on a phone-shaped window (`phoneShaped`). Its keys work anywhere in
// it except a text field or an open menu; Ctrl+S works in a field too. Its own chunk (`./index.ts`).

import { ArrowLeftIcon, ChevronRightIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { Splitter } from "@ngfxe/ui-kit/components/splitter";
import { Tabs, TabsContent } from "@ngfxe/ui-kit/components/tabs";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { cn } from "@ngfxe/ui-kit/utils";

import type { Skin5Package, SkinDraft, SkinPackage } from "@ngfxe/core";

import { HomeBar, HomeWay } from "../chrome";
import type { SkinOpened } from "../../core/types";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useWayBack } from "../../shared/wayBack";
import { useApp, useAppStore } from "../../store/context";
import type { AppStore } from "../../store/store";
import { dashes, errorText } from "../../shared/lib/text";
import { Canvas } from "./Canvas";
import { TOOLS } from "./CanvasBars";
import { useLiveCheck } from "./checks";
import { Checklist } from "./Checklist";
import { Structure } from "./Structure";
import { StructureAsks } from "./StructureAsks";
import { COMMAND_LETTERS, ctrlHeldWords, letterOf, modHeld } from "./keys";
import {
  draftOf,
  draftRefused,
  keeperOf,
  keptAt,
  layersKept,
  mirrorKept,
  newDraftId,
  useDraftLock,
  wantOf,
  type Hold,
} from "./drafts";
import { HintLine } from "./HintLine";
import { followSelection } from "./structureState";
import { readManifest } from "./open";
import { MirrorLine } from "./MirrorLine";
import { flipNow, makeSymmetricNow } from "./MirrorPanel";
import {
  columnFits,
  columnWidths,
  PANEL_LEAST_PX,
  panelsLaidOut,
  panelsOverOf,
  panelWidths,
  SidePanel,
  usePanelsOver,
  useWidth,
  type PanelsOver,
} from "./Panels";
import { ShortcutSheet, shortcutsOn, singleKeysAllow } from "./Shortcuts";
import { canonicalText } from "../../model/skin-edit/canonical";
import { measurePictures, newPicturesOf } from "./pictureSizes";
import { Properties } from "./Properties";
import { copyWhy, saveLine, useSaves } from "./save";
import {
  createSession,
  docNow,
  handedOver,
  handedTo,
  holdPictures,
  SessionContext,
  useSession,
  useSessionStore,
  type Session,
  type Want,
} from "./session";
import { setEditorText } from "./textHook";
import { leaveEditor, TopRow } from "./TopRow";
import { Readout } from "./Readout";
import { readoutOf } from "./CanvasBars";
import { typingIn } from "./useCanvasKeys";
import { redoSaid, refuse, say, undoSaid } from "./voice";

/** A skin opened with a draft, asked first; `refused`: why the draft did not resume (the core's words). */
interface Asked {
  readonly pkg: SkinPackage;
  readonly opened: SkinOpened;
  readonly manifest: Skin5Package;
  readonly want: Want;
  readonly draft: Pick<SkinDraft, "id" | "changed" | "title">;
  readonly refused: string | null;
}

/** The skin as it opened: its session; a draft to resume or not; or why it did not open. */
type Opened = { session: Session } | { ask: Asked } | { error: string };

/** Whether `opened` is a session of the skin `id` (a copy the editor went on with is one, under its id). */
function editsPackage(opened: Opened | null, id: string): boolean {
  return opened !== null && "session" in opened && opened.session.getState().pkg.id === id;
}

/** A session of what `a` opened: the saved skin, or its draft resumed; the draft kept under `a.draft`'s id. */
async function sessionOf(store: AppStore, a: Asked, resume: boolean): Promise<Session> {
  const s = await openedSession(store, a, resume);
  // each picture's size as it loads: the outlines are drawn in its pixels
  s.getState().setPictureSizes(await measurePictures(s.getState().pictures));
  return s;
}

async function openedSession(store: AppStore, a: Asked, resume: boolean): Promise<Session> {
  const { pkg, opened, manifest } = a;
  if (!resume) {
    return createSession(pkg, manifest, opened.pictures, a.want, Date.now, opened.builtin, { id: a.draft.id });
  }
  const d = await store.getState().readSkinDraft(a.draft.id);
  // a draft from an older build is not read: discarded, and said
  const older = draftRefused(d.manifest);
  if (older !== null) {
    store.getState().discardSkinDraft(a.draft.id);
    throw new Error(older);
  }
  const read = readManifest(d.manifest);
  if ("error" in read) throw new Error(read.error);
  const kept = wantOf(d.editor);
  const want = a.want.look === undefined && a.want.view === undefined ? kept : a.want;
  const mirror = mirrorKept(d.editor);
  const layers = layersKept(d.editor);
  // its new pictures read whole and its copies, which its save sends again
  const pictures = await newPicturesOf(d.pictures);
  const copies = new Map(d.copies.map((c) => [c.name, c.from] as const));
  return createSession(pkg, manifest, { ...opened.pictures, ...d.pictures }, want, Date.now, opened.builtin, {
    id: a.draft.id,
    resumed: read.doc,
    pictures,
    copies,
    ...(mirror === undefined ? {} : { mirror }),
    ...(layers === undefined ? {} : { layers }),
  });
}

export function SkinEditor() {
  const store = useAppStore();
  const id = useApp((s) => s.editing?.package ?? "");
  const resumeId = useApp((s) => s.editing?.draft ?? null);
  const listed = useApp((s) => s.skins !== null);
  const found = useApp((s) => s.skins?.packages.some((p) => p.id === s.editing?.package) === true);
  // a session handed over (a copy saved under this id): taken, not opened again
  const [opened, setOpened] = useState<Opened | null>(() => {
    const s = handedTo(id);
    return s === null ? null : { session: s };
  });
  useEffect(() => {
    handedOver();
  }, []);
  // the library listed again as the editor opens, so another tab's draft is among the drafts
  const [before, setBefore] = useState(() => store.getState().skins);
  useEffect(() => {
    store.getState().refreshSkins();
  }, [store]);
  const fresh = useApp((s) => s.skins !== null && s.skins !== before);
  // the draft's id: the session's; else the draft the door resumes, the skin's draft, or a new one's id
  const draftId = useApp((s) => {
    if (opened !== null && "session" in opened) return opened.session.getState().draft;
    if (opened !== null && "ask" in opened) return opened.ask.draft.id;
    const pkg = s.skins?.packages.find((p) => p.id === id);
    if (s.skins === null || !fresh || pkg === undefined) return null;
    return resumeId ?? draftOf(pkg, s.skins.drafts)?.id ?? newDraftId(pkg, s.skins.packages, s.skins.drafts);
  });
  // held in this tab alone; when another takes it over, this one's draft is released and the skin opens again once
  // taken back
  const lock = useDraftLock(draftId, () => {
    if (opened !== null && "session" in opened) keeperOf(opened.session, store).drop();
    setOpened(null);
  });
  const hold = lock.hold;
  const takeOver = () => {
    setBefore(store.getState().skins);
    store.getState().refreshSkins();
    lock.takeOver();
  };
  useEffect(() => {
    // already open (a copy the session went on with), asked, or refused: not opened again
    if (hold !== "held" || !found || editsPackage(opened, id) || opened !== null || draftId === null) return;
    const st = store.getState();
    const pkg = st.skins?.packages.find((p) => p.id === id);
    if (pkg === undefined) return;
    const want = { look: st.editing?.skin, view: st.editing?.view };
    const draft = resumeId === null ? draftOf(pkg, st.skins?.drafts ?? []) : null;
    let live = true;
    st.openSkinPackage(pkg)
      .then(async (o) => {
        const read = readManifest(o.manifest);
        if ("error" in read) return read;
        const asked: Asked = {
          pkg,
          opened: o,
          manifest: read.doc,
          want,
          draft: draft ?? { id: draftId, changed: 0, title: read.doc.title },
          refused: null,
        };
        if (draft !== null) return { ask: asked };
        try {
          return { session: await sessionOf(store, asked, resumeId !== null) };
        } catch (e) {
          return resumeId === null ? { error: errorText(e) } : { ask: { ...asked, refused: errorText(e) } };
        }
      })
      .then(
        (next: Opened) => {
          if (live) setOpened(next);
        },
        (e: unknown) => {
          if (live) setOpened({ error: errorText(e) });
        },
      );
    return () => {
      live = false;
    };
  }, [store, id, found, opened, hold, draftId, resumeId]);
  const answer = (a: Asked, resume: boolean) => {
    sessionOf(store, a, resume).then(
      (session) => {
        setOpened({ session });
      },
      (e: unknown) => {
        setOpened({ ask: { ...a, refused: errorText(e) } });
      },
    );
  };
  const failed =
    opened !== null && "error" in opened
      ? opened.error
      : listed && !found && !editsPackage(opened, id)
        ? `No skin has the id ${id}.`
        : null;
  // the way back keeps a change as a draft first (`leaveEditor`)
  const leave = (to: "skins" | "home") => {
    if (opened !== null && "session" in opened) {
      void leaveEditor(opened.session, store, to);
      return;
    }
    store.getState().closeSkinEditor();
    if (to === "home") store.getState().goHome();
  };
  useWayBack(() => {
    leave("skins");
  });
  return (
    <div className="@container/page flex h-full flex-col bg-background" data-skin-editor={id}>
      {/* ← All phones › Skin editor, each a way back; a phone-sized window has the arrow to the Skin editor alone */}
      {/* its crumb a page's title, the bar giving way as the Skin editor's page does */}
      <HomeBar skins={false} titled>
        <HomeWay
          bare="never"
          className="@max-[30rem]/page:hidden"
          onClick={() => {
            leave("home");
          }}
        />
        <ChevronRightIcon
          aria-hidden="true"
          className="size-icon-xs shrink-0 text-muted-foreground @max-[30rem]/page:hidden"
        />
        <Button
          variant="ghost"
          size="sm"
          className="min-w-control-sm shrink-0"
          aria-label="Back to Skin editor"
          onClick={() => {
            leave("skins");
          }}
        >
          <ArrowLeftIcon className="hidden @max-[30rem]/page:block" />
          <span className="@max-[30rem]/page:sr-only">Skin editor</span>
        </Button>
      </HomeBar>
      {failed === null && (hold === "elsewhere" || hold === "taken") ? (
        <Elsewhere
          hold={hold}
          takeOver={takeOver}
          back={() => {
            leave("skins");
          }}
        />
      ) : failed === null && opened !== null && "ask" in opened ? (
        <ResumeAsk
          ask={opened.ask}
          answer={answer}
          back={() => {
            leave("skins");
          }}
        />
      ) : failed !== null ? (
        <div className="flex flex-col items-start gap-3 p-6" role="alert">
          <p className="text-body">This skin did not open: {failed}</p>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              store.getState().closeSkinEditor();
            }}
          >
            <ArrowLeftIcon /> Skin editor
          </Button>
        </div>
      ) : opened === null || !("session" in opened) ? (
        <p className="p-6 text-body text-muted-foreground" role="status">
          Opening the skin…
        </p>
      ) : (
        <div className="min-h-0 flex-1">
          <SessionContext value={opened.session}>
            <Editing />
          </SessionContext>
        </div>
      )}
    </div>
  );
}

/** Another tab holds the draft: take it over here, or go back to the Skin editor. */
function Elsewhere({
  hold,
  takeOver,
  back,
}: {
  hold: Exclude<Hold, "asking" | "held">;
  takeOver: () => void;
  back: () => void;
}) {
  return (
    <Dialog
      open
      onClose={back}
      title={hold === "taken" ? "This skin was taken over in another tab" : "This skin is open in another tab"}
      description={
        hold === "taken"
          ? "Its changes are kept there. Take it over to edit here."
          : "Only one tab can edit a skin. Take it over to edit here; that tab's changes are kept."
      }
      footer={
        <>
          <Button variant="outline" onClick={back}>
            Back to Skin editor
          </Button>
          <Button onClick={takeOver}>Take it over here</Button>
        </>
      }
    />
  );
}

/** A skin opened with a draft: open the saved skin or resume the draft; × goes back to Skins. */
function ResumeAsk({
  ask,
  answer,
  back,
}: {
  ask: Asked;
  answer: (a: Asked, resume: boolean) => void;
  back: () => void;
}) {
  // the time said from when it was asked
  const [now] = useState(() => Date.now());
  const at = keptAt(ask.draft.changed, now);
  return (
    <Dialog
      open
      onClose={back}
      title={`${dashes(ask.draft.title)} has a draft`}
      description={`Its unsaved changes were kept as a draft at ${at}.`}
      footer={
        <>
          <Button
            variant="outline"
            onClick={() => {
              answer(ask, false);
            }}
          >
            Open the saved skin
          </Button>
          <Button
            onClick={() => {
              answer(ask, true);
            }}
          >
            {`Resume the draft (from ${at})`}
          </Button>
        </>
      }
    >
      {ask.refused === null ? null : (
        <p className="text-body text-destructive" role="alert">
          {`The draft did not open: ${ask.refused}`}
        </p>
      )}
    </Dialog>
  );
}

/** The core's live check (`./checks.ts`), in its own component so a change re-renders it alone. */
function LiveCheck() {
  useLiveCheck();
  return null;
}

function Editing() {
  const store = useAppStore();
  const session = useSessionStore();
  const view = useSession((s) => s.view.view);
  const fits = useSession((s) => docNow(s).manifest.fits);
  const box = useRef<HTMLDivElement>(null);
  // read-only on a phone-shaped window: the panels and the canvas do not fit together
  const shell = useShellLayout();
  const readOnly = shell.phoneShaped;
  // a phone turned on its side: the rows beside the canvas, the top row one line, so the canvas keeps the height
  const turned = readOnly && shell.turned;
  const comfortable = shell.density === "comfortable";
  const saved = useSession((s) => saveLine(s.save, s.pkg.id));
  const refused = useSession((s) => s.save.kind === "refused");
  const notKept = useSession((s) => s.keptFailed);
  const leaving = useSession((s) => s.leaving);
  // the side panels (`./Panels.tsx`): in their columns or folded to rails as the person left them, while the canvas
  // keeps its least width
  const width = useWidth(box);
  const panelsOpen = useApp((s) => s.skinPanels);
  const over = usePanelsOver();
  const asLeft = panelsLaidOut(width, panelsOpen, comfortable);
  // the properties shown over the canvas from their rail: the structure on its rail while they stand there, so that
  // the canvas is not left a strip between them
  const laid: typeof asLeft =
    asLeft.right === "rail" && over.right && asLeft.left === "column" ? { ...asLeft, left: "rail" } : asLeft;
  const panelPx = panelWidths(width, comfortable);
  // each column as wide as its splitter left it (`./Panels.tsx`), a panel over the canvas the editor's own
  const sizes = useApp((s) => s.skinPanelSizes);
  const columns = columnWidths(width, laid, sizes, comfortable);
  const setOver = (f: (o: PanelsOver) => PanelsOver) => {
    const s = panelsOverOf(session);
    s.setState(f(s.getState()));
  };
  const panelsNow = useRef({ laid, panelsOpen });
  useEffect(() => {
    panelsNow.current = { laid, panelsOpen };
  });
  useEffect(() => keeperOf(session, store).start(), [session, store]);
  useEffect(() => holdPictures(session), [session]);
  // the structure's rows follow what the canvas selects (`./structureState.ts`)
  useEffect(() => followSelection(session), [session]);
  // its document as the canonical text a save writes, for the test drivers (`./textHook.ts`)
  useEffect(() => {
    setEditorText(() => {
      const st = session.getState();
      return canonicalText({ ...docNow(st).manifest, version: st.saved.version });
    });
    return () => {
      setEditorText(null);
    };
  }, [session]);
  const { save } = useSaves();
  useEffect(() => {
    const root = box.current;
    const keyDown = (e: KeyboardEvent) => {
      const t = e.target;
      if (e.defaultPrevented || !(t === document.body || (t instanceof Node && root?.contains(t) === true))) return;
      // a letter read on any layout, AltGr not Ctrl (`./keys.ts`)
      const key = letterOf(e);
      const st = session.getState();
      const mod = modHeld(e);
      // Ctrl+S, also in a field: a person's own skin saved, a built-in one's copy asked
      if (mod && key === "s" && !e.altKey && !(t instanceof Element && t.closest("[role=menu]") !== null)) {
        e.preventDefault();
        if (readOnly) return;
        if (!st.pkg.built_in) void save();
        else if (copyWhy(st) === null) st.askCopy(true);
        return;
      }
      if (typingIn(t)) return;
      // a character pressed alone while single-key shortcuts are off (`./Shortcuts.tsx`): left to the browser
      if (!singleKeysAllow(e)) return;
      // ?: the shortcut sheet
      if (e.key === "?" && !mod && !e.altKey) {
        shortcutsOn.setState({ open: true });
        e.preventDefault();
        return;
      }
      if (!mod) {
        // the mirror's commands: Make symmetric (Shift+M), Flip (Shift+H)
        if (e.shiftKey && !e.altKey && (key === "m" || key === "h")) {
          if (readOnly) return;
          if (key === "m") makeSymmetricNow(session);
          else flipNow(session);
          e.preventDefault();
          return;
        }
        // a tool by its letter; Shift never arms a tool (Shift with a letter is another command)
        if (e.shiftKey || e.altKey) return;
        if (key === "m" && !readOnly) {
          st.setMirror(!st.mirror);
          e.preventDefault();
          return;
        }
        const tool = key === null ? undefined : TOOLS.find((x) => x.letter?.toLowerCase() === key);
        if (tool === undefined || (readOnly && tool.id !== "select" && tool.id !== "hand")) return;
        st.setTool(tool.id);
      } else if (readOnly) {
        return;
      } else if (e.key === "\\" || e.code === "Backslash") {
        // Ctrl+\: both panels folded where one stands in its column, else both opened
        const { laid: now } = panelsNow.current;
        const fold = now.left === "column" || now.right === "column";
        store.getState().setSkinPanel("left", !fold);
        store.getState().setSkinPanel("right", !fold);
        panelsOverOf(session).setState({ left: false, right: false });
      } else if (key === "z" && !e.shiftKey) {
        undoSaid(session);
      } else if ((key === "z" && e.shiftKey) || key === "y") {
        redoSaid(session);
      } else {
        // a tool's letter with Ctrl held does nothing, and the hint says why; other letters are the browser's
        const tool =
          key === null || e.altKey || COMMAND_LETTERS.has(key)
            ? undefined
            : TOOLS.find((x) => x.letter?.toLowerCase() === key);
        if (tool === undefined) return;
        refuse(session, ctrlHeldWords(key ?? "", tool.words));
      }
      e.preventDefault();
    };
    document.addEventListener("keydown", keyDown);
    return () => {
      document.removeEventListener("keydown", keyDown);
    };
  }, [session, readOnly, save, store]);
  return (
    <div ref={box} className="h-full" data-read-only={readOnly ? "" : undefined} data-skin-editing="">
      <LiveCheck />
      {readOnly ? null : <StructureAsks />}
      <ShortcutSheet />
      <Tabs
        fill
        value={String(view)}
        onValueChange={(v) => {
          session.getState().showView(Number(v));
        }}
      >
        <TopRow readOnly={readOnly} oneLine={turned} />
        <TabsContent value={String(view)}>
          <div
            className={cn(
              "grid h-full",
              turned
                ? // a phone turned on its side: the view's rows beside the canvas in a little under half its width
                  "grid-cols-[minmax(0,55fr)_minmax(0,45fr)] grid-rows-[minmax(0,1fr)_auto]"
                : readOnly
                  ? // a phone's window: the canvas first, the view's rows under it in a little under half
                    "grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,55fr)_minmax(0,45fr)_auto]"
                  : "grid-cols-[auto_minmax(0,1fr)_auto] grid-rows-[minmax(0,1fr)_auto]",
            )}
            data-panels={
              readOnly
                ? undefined
                : laid.left === "column" && laid.right === "column"
                  ? "open"
                  : laid.left === "rail" && laid.right === "rail"
                    ? "folded"
                    : "one"
            }
          >
            {readOnly ? null : (
              <SidePanel
                side="left"
                name="the structure"
                title="Structure"
                titleId="ngfxe-skin-structure"
                width={laid.left === "column" ? columns.left : panelPx.left}
                laid={laid.left}
                over={laid.left === "rail" && over.left}
                canStand={columnFits(width, "left", laid, comfortable)}
                onShow={() => {
                  // the structure first: the properties go back to their rail where both cannot stand, and it is said
                  const moved =
                    laid.right === "column" &&
                    !columnFits(width, "right", { left: "column", right: "rail" }, comfortable);
                  store.getState().setSkinPanel("left", true);
                  // the properties shown over the canvas go back to their rail too
                  setOver(() => ({ left: false, right: false }));
                  if (moved) say(session, "Structure shown; properties on their rail");
                }}
                onOver={(o) => {
                  setOver((was) => ({ ...was, left: o }));
                }}
                onFold={() => {
                  store.getState().setSkinPanel("left", false);
                }}
                splitter={
                  <Splitter
                    label="Resize the structure"
                    value={columns.left}
                    min={PANEL_LEAST_PX.left}
                    max={columns.most.left}
                    onChange={(px) => {
                      store.getState().setSkinPanelSize("left", px);
                    }}
                    onReset={() => {
                      store.getState().setSkinPanelSize("left", null);
                    }}
                    // over the column's own border, its line drawn once
                    className="absolute inset-y-0 -right-px"
                  />
                }
              >
                <Structure
                  skinPart={
                    laid.left === "column"
                      ? {
                          kept: sizes.skin,
                          onSize: (px) => {
                            store.getState().setSkinPanelSize("skin", px);
                          },
                        }
                      : undefined
                  }
                />
              </SidePanel>
            )}
            <Canvas readOnly={readOnly} />
            {readOnly ? (
              // its controls' hit bands kept inside the window
              <aside
                className={cn(
                  "flex min-h-0 flex-col overflow-x-clip border-border bg-card",
                  turned ? "border-l" : "border-t",
                )}
              >
                <Checklist readOnly={readOnly} />
              </aside>
            ) : (
              <SidePanel
                side="right"
                name="the properties"
                title="Properties"
                titleId="ngfxe-skin-properties"
                width={laid.right === "column" ? columns.right : panelPx.right}
                laid={laid.right}
                over={laid.right === "rail" && over.right}
                canStand={columnFits(width, "right", laid, comfortable)}
                onShow={() => {
                  store.getState().setSkinPanel("right", true);
                  setOver((o) => ({ ...o, right: false }));
                }}
                onOver={(o) => {
                  setOver((was) => ({ ...was, right: o }));
                }}
                onFold={() => {
                  store.getState().setSkinPanel("right", false);
                }}
                splitter={
                  <Splitter
                    label="Resize the properties"
                    pane="after"
                    value={columns.right}
                    min={PANEL_LEAST_PX.right}
                    max={columns.most.right}
                    onChange={(px) => {
                      store.getState().setSkinPanelSize("right", px);
                    }}
                    onReset={() => {
                      store.getState().setSkinPanelSize("right", null);
                    }}
                    className="absolute inset-y-0 -left-px"
                  />
                }
              >
                <Properties />
              </SidePanel>
            )}
            {/* the status line: the hint, the mirror's line, the readout, the last save, the draft's refusal and
                what the skin fits; two rows only where narrow */}
            {/* the hint's first line and the statuses on one baseline, the hint keeping its second line's room */}
            <footer
              className="col-span-full flex min-h-control-sm flex-wrap items-baseline gap-x-4 gap-y-1 border-t border-border bg-card px-3 py-1 text-note text-muted-foreground"
              data-skin-foot-bar=""
            >
              {readOnly ? (
                <span className="min-w-0 flex-1" data-skin-foot="">
                  Editing needs a larger window.
                </span>
              ) : (
                <HintLine />
              )}
              <span className="ml-auto flex min-w-0 flex-wrap items-baseline justify-end gap-x-4 gap-y-1">
                {readOnly ? null : <MirrorLine />}
                {readOnly ? null : (
                  <Readout writeRef={readoutOf(session)} className="w-60 text-right @max-[64rem]/page:hidden" />
                )}
                {readOnly || saved === null ? null : (
                  <span
                    data-skin-foot=""
                    role={refused ? "alert" : "status"}
                    className={refused ? "text-destructive" : undefined}
                  >
                    {saved}
                  </span>
                )}
                {readOnly || notKept === null ? null : (
                  <span data-skin-draft-foot="" role="alert" className="text-destructive">
                    {`Draft not kept: ${notKept}${leaving ? " Press Back again to leave without it." : ""}`}
                  </span>
                )}
                {fits.length > 0 ? <span className="whitespace-nowrap">{`Fits ${fits.join(", ")}`}</span> : null}
              </span>
            </footer>
          </div>
        </TabsContent>
      </Tabs>
    </div>
  );
}
