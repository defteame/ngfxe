// SPDX-License-Identifier: MPL-2.0
// The page: Home, a model's page, a new phone's dialog, Skins and the skin editor (its own chunk, behind its flag),
// *Try it*'s page, or the running phone. Around them: the kit's `ThemeProvider`, the shell's layout
// (`../shared/layout/ShellProvider.tsx`; the desktop's always in the desktop app), the stage, the page's key listeners,
// the command palette and the toasts. A drop anywhere goes by what it holds: content to the running phone, firmware
// files to a model's page's build, flash images and exported phones (folders too) to the library. A plain line shows
// while the core starts, and when it cannot.

import { DownloadIcon } from "lucide-react";
import { Suspense, useEffect, useState } from "react";

import { MODAL } from "@ngfxe/ui-kit/components/surface";
import { TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { keepPresses } from "@ngfxe/ui-kit/moved-press";
import { cn } from "@ngfxe/ui-kit/utils";
import { host, inDesktop } from "../core/env";
import { flagOn, pageEnv, pageFlags } from "../core/flags";
import { ShellProvider } from "../shared/layout/ShellProvider";
import { useAndroidBack } from "./back";
import { installKeys } from "./keyListeners";
import { KeymapEditor } from "../features/keymap/KeymapEditor";
import { titleOf } from "../model/options/dsp";
import { Home } from "../features/home/Home";
import { ModelPage } from "../features/home/ModelPage";
import { Skins } from "../features/skins";
import { loadSkinEditor } from "../features/skin-editor";
import { chunk, HomeBar, lateWindow, onChunkFailed } from "../features/chrome";
import {
  loadCardAsks,
  loadExportDialog,
  loadFilesDialog,
  loadInstanceDialog,
  loadMemoryCardDialog,
  loadSyncDialog,
} from "../features/files";
import { useAndroidBars } from "../features/phone/immersive";
import { PhoneScreen } from "../features/phone/PhoneScreen";
import { usePanelStart } from "../features/phone/shell/panelStart";
import { TryIt } from "../features/try/TryIt";
import { CommandPalette } from "./CommandPalette";
import { Installable } from "../features/pwa";
import { AppUpdate } from "../features/update";
import { ImageSourceDialog } from "../features/image-source";
import { NoticesDialog } from "../features/notices";
import { StorageDialog } from "../features/storage";
import { OtherEmulatorsDialog } from "../features/emulators";

import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";
import { Toasts } from "./Toasts";
import { hostCan } from "../store/can";
import { useApp, useAppStore, useCore } from "../store/context";
import { phoneName } from "../store/phones";
import { useDrop } from "./useDrop";
import { useScreenOn } from "./screenOn";
import { browserCounts, watchCounts } from "../store/counts";
import { countsUrl } from "../model/counts/counts";
import { PageBoundary } from "./PageBoundary";
import { PageFailure } from "./PageFailure";
import { StartFailure } from "./StartFailure";
import { Starting } from "./Starting";

/** Credits and notices: its own chunk, loaded the first time it opens. */
const CreditsDialog = lateWindow(() => import("../features/credits/CreditsDialog").then((m) => m.CreditsDialog));
/** The quick guide: its own chunk, loaded the first time it opens. */
const GuideDialog = lateWindow(() => import("../features/guide/GuideDialog").then((m) => m.GuideDialog));
/** Privacy, the notice's words: its own chunk, put on the page (closed) once the first frames are drawn (`WARM_MS`), so
 *  its first opening shows at once, without waiting for the fetch or for React's suspense delay. */
const PrivacyNote = lateWindow(() => import("../features/privacy/PrivacyNote").then((m) => m.PrivacyNote));
/** How long after the page is shown the Privacy notice is put on it, closed, ms. */
const WARM_MS = 1500;

/** Whether a dialog has been open once: it stays on the page after its first opening, so it closes with its own
 *  motion. */
function useOpenedOnce(open: boolean): boolean {
  const [once, setOnce] = useState(open);
  if (open && !once) setOnce(true);
  return once || open;
}
/** The kit's gallery (`?view=kit` on the demo core, or the dev server): every token and component in both densities.
 *  Its own chunk, never loaded otherwise. */
const Gallery = chunk(() => import("@ngfxe/ui-kit/gallery").then((m) => m.Gallery));
/** Whether the page was opened as the kit's gallery. */
function kitView(): boolean {
  const q = new URLSearchParams(window.location.search);
  return q.get("view") === "kit" && (import.meta.env.DEV || q.get("core") === "demo");
}

/** The skin editor: its own chunk, loaded the first time it opens (or when a pointer rests on its door). */
const SkinEditor = chunk(loadSkinEditor);

/** Diagnostics: its own chunk, loaded the first time it opens. */
const DiagnosticsDialog = lateWindow(() =>
  import("../features/diagnostics/DiagnosticsDialog").then((m) => m.DiagnosticsDialog),
);

/** A stopped phone's files in a window, and *Export all content…*: the files browser's chunk, loaded the first time one
 *  opens (or the running phone's section shows it). */
const FilesDialog = lateWindow(loadFilesDialog);
const ExportDialog = lateWindow(loadExportDialog);
const InstanceDialog = lateWindow(loadInstanceDialog);
const MemoryCardDialog = lateWindow(loadMemoryCardDialog);
const CardAsks = lateWindow(loadCardAsks);
const SyncDialog = lateWindow(loadSyncDialog);

/** What stands in the place of a part of the page that failed as it was drawn. */
const failed = (again: () => void) => <PageFailure again={again} />;

/** The page in its appearance: the theme's provider over the store's mode and hue (the commands, the palette and the
 *  menus read and set them there), with density and theme kept per device. A failure of the page as it is drawn that its
 *  view's own boundary does not hold ends here, never in an empty page. */
export function App() {
  usePanelStart();
  const store = useAppStore();
  const mode = useApp((s) => s.mode);
  const hue = useApp((s) => s.hue);
  return (
    <ThemeProvider
      mode={mode}
      hue={hue}
      onMode={(m) => {
        store.getState().setMode(m);
      }}
      onHue={(h) => {
        store.getState().setHue(h);
      }}
    >
      <ShellProvider host={inDesktop() ? "desktop" : "web"}>
        <PageBoundary instead={failed}>
          <PageTitle />
          <AppBody />
        </PageBoundary>
      </ShellProvider>
    </ThemeProvider>
  );
}

/** The browser's tab and the desktop's window: the running phone's name (its face's title for a phone with none) with
 *  its speed, else the Skin editor's on its pages. Apart from the page, which isn't drawn again for a speed. */
function PageTitle() {
  const title = useApp((s) =>
    s.phone ? titleOf(phoneName(s, s.phone.key) ?? s.phone.face.title, s.phone, s.pulse.pace.pct) : undefined,
  );
  const onSkins = useApp((s) => s.route === "skins" || s.route === "skin-editor");
  useEffect(() => {
    document.title = title ?? (onSkins ? "Skin editor" : "ngfxe");
  }, [title, onSkins]);
  return null;
}

function AppBody() {
  useAndroidBars();
  useAndroidBack();
  useScreenOn();
  const store = useAppStore();
  const core = useCore();
  const phase = useApp((s) => s.phase);
  const goesOn = useApp((s) => s.goesOn);
  const startError = useApp((s) => s.startError);
  const silent = useApp((s) => s.storageSilent);
  const stage = useApp((s) => s.stage);
  const dsp = useApp((s) => s.dsp);
  const running = useApp((s) => s.phone !== null);
  const route = useApp((s) => s.route);
  // the skin editor's package, where its route shows it (its door is on the Skins page, behind its flag)
  const editing = useApp((s) =>
    s.route === "skin-editor" && flagOn(pageFlags(), "skins.editor") ? (s.editing?.package ?? null) : null,
  );
  // *Try it* (`?try=<id>`): its page until its phone opens, or why it cannot
  const trying = useApp((s) => s.tryIt !== null);
  const dropping = useDrop(store, core);
  // Credits and notices' chunk and the quick guide's, fetched the first time each opens; each kept once it has opened
  // (it closes with its own motion)
  const creditsOpen = useOpenedOnce(useApp((s) => s.dialog === "credits"));
  const guideOpen = useOpenedOnce(useApp((s) => s.dialog === "guide"));
  const sourceOpen = useOpenedOnce(useApp((s) => s.dialog === "image-source"));
  const storageOpen = useOpenedOnce(useApp((s) => s.dialog === "storage"));
  const noticesOpen = useOpenedOnce(useApp((s) => s.dialog === "notices"));
  const emulatorsOpen = useOpenedOnce(useApp((s) => s.dialog === "emulators"));
  const diagnosticsOpen = useOpenedOnce(useApp((s) => s.dialog === "diagnostics"));
  const filesOpen = useOpenedOnce(useApp((s) => s.filesOpen !== null));
  const exportOpen = useOpenedOnce(useApp((s) => s.exportOpen !== null));
  const instanceOpen = useOpenedOnce(useApp((s) => s.instanceOpen !== null));
  const cardOpen = useOpenedOnce(useApp((s) => s.cardOpen !== null));
  const cardAsks = useOpenedOnce(useApp((s) => s.cardAsk !== null || s.cardMissing !== null));
  const syncOpen = useOpenedOnce(useApp((s) => s.dialog === "sync"));
  const privacyOpen = useOpenedOnce(useApp((s) => s.dialog === "privacy"));
  const [warm, setWarm] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => {
      setWarm(true);
    }, WARM_MS);
    return () => {
      clearTimeout(t);
    };
  }, []);

  useEffect(() => {
    onChunkFailed((words) => {
      store.getState().setBanner(words);
    });
    return () => {
      onChunkFailed(null);
    };
  }, [store]);
  useEffect(() => {
    document.documentElement.dataset.stage = stage;
  }, [stage]);
  useEffect(() => {
    window.scrollTo(0, 0);
  }, [running]);
  useEffect(() => installKeys(store, core), [store, core]);
  // the phone's keys act as a finger comes down, and an iPhone's tick is the stage's own (`TapArea`)
  useEffect(() => keepPresses("[data-key], [data-tap-tick]"), []);
  // the app's opt-in counts: watched where the page's environment names ngfxe's gateway, sent while turned on
  useEffect(() => {
    const url = countsUrl(pageEnv()?.internet?.relay);
    return url === null ? undefined : watchCounts(store, core, browserCounts(url));
  }, [store, core]);
  // leaving the page while a phone runs or a skin draft's keep is pending asks first, where the browser lets a page ask
  // (in the browser's own words; the keep is made at once meanwhile). A host with its own window (the desktop) asks
  // through its core instead, below; the Android app keeps a phone it leaves
  const desktop = useApp((s) => hostCan(s, "host_files"));
  const keeping = useApp((s) => s.skinKeeping);
  const leaveAsks = useApp((s) => (s.phone !== null || s.skinKeeping) && !desktop && host() === "browser");
  // the desktop's window holds its close while a skin draft's keep is pending: a close asked meanwhile is the page's
  // (`closeAsked`), which closes the window once the draft is kept
  useEffect(() => {
    if (desktop) core.holdClose?.(keeping);
  }, [core, desktop, keeping]);
  // the host's window asked to close while a phone runs (the desktop's close button): asked as Stop asks; the window
  // closes once the phone has stopped, and Cancel keeps both
  useEffect(
    () =>
      core.on("closeAsked", () => {
        store.getState().askClose();
      }),
    [store, core],
  );
  // the window closes once nothing is pending: a phone stopped to be deleted once it is deleted (closing earlier would
  // leave it there), a skin draft once it is kept
  const closing = useApp((s) => s.closeAsked && s.phone === null && s.removing === null && !s.skinKeeping);
  useEffect(() => {
    if (closing) store.getState().closeWindow();
  }, [closing, store]);
  useEffect(() => {
    if (!leaveAsks) return;
    const ask = (e: BeforeUnloadEvent) => {
      e.preventDefault();
    };
    window.addEventListener("beforeunload", ask);
    return () => {
      window.removeEventListener("beforeunload", ask);
    };
  }, [leaveAsks]);

  if (kitView())
    return (
      <TooltipProvider>
        <Suspense fallback={null}>
          <Gallery />
        </Suspense>
      </TooltipProvider>
    );
  if (phase === "starting" || (goesOn && !running)) return <Starting silent={silent} />;
  if (phase === "failed")
    return (
      <StartFailure
        message={startError ?? "The emulator did not start. Reload the page to try again."}
        lle={dsp === "lle"}
      />
    );
  return (
    <TooltipProvider>
      <PageBoundary key={running ? "phone" : trying ? "try" : route} instead={failed}>
        {running ? (
          <PhoneScreen />
        ) : trying ? (
          <TryIt />
        ) : (
          <>
            {editing !== null ? (
              <Suspense fallback={<EditorOnItsWay />}>
                <SkinEditor key={editing} />
              </Suspense>
            ) : route === "model" ? (
              <ModelPage />
            ) : route === "skins" ? (
              <Skins />
            ) : (
              <Home />
            )}
            <KeymapEditor />
          </>
        )}
      </PageBoundary>
      <CommandPalette />
      {creditsOpen ? <CreditsDialog /> : null}
      {guideOpen ? <GuideDialog /> : null}
      {diagnosticsOpen ? <DiagnosticsDialog /> : null}
      {privacyOpen || warm ? <PrivacyNote asked={privacyOpen} /> : null}
      {filesOpen ? <FilesDialog /> : null}
      {exportOpen ? <ExportDialog /> : null}
      {instanceOpen ? <InstanceDialog /> : null}
      {cardOpen ? <MemoryCardDialog /> : null}
      {cardAsks ? <CardAsks /> : null}
      {syncOpen ? <SyncDialog /> : null}
      {sourceOpen ? <ImageSourceDialog /> : null}
      {storageOpen ? <StorageDialog /> : null}
      {noticesOpen ? <NoticesDialog /> : null}
      {emulatorsOpen ? <OtherEmulatorsDialog /> : null}
      <Toasts />
      <Installable />
      <AppUpdate />
      {dropping ? (
        <div
          className="bg-scrim pointer-events-none fixed inset-0 z-(--z-toast) grid place-items-center p-4"
          aria-hidden="true"
          data-drop-overlay={dropping.kind}
        >
          {/* the page quieted under it (a faint tint would leave the page competing with the target) */}
          <div className={cn(MODAL, "flex max-w-md flex-col items-center gap-2 px-8 py-6 text-center")}>
            <span className="grid size-control place-items-center rounded-md bg-selected text-primary">
              <DownloadIcon className="size-icon" />
            </span>
            <strong className="font-heading text-title font-semibold tracking-tight">{dropping.title}</strong>
            {dropping.lines.map((l) => (
              <span key={l} className="text-body text-muted-foreground">
                {l}
              </span>
            ))}
          </div>
        </div>
      ) : null}
    </TooltipProvider>
  );
}

/** The skin editor while its chunk is on its way: the app's bar, and a word. */
function EditorOnItsWay() {
  return (
    <div className="flex h-full flex-col bg-background">
      <HomeBar />
      <p className="p-6 text-body text-muted-foreground" role="status">
        Opening the skin editor…
      </p>
    </div>
  );
}
