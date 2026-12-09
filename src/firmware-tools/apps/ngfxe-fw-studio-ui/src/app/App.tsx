// SPDX-License-Identifier: MPL-2.0
// The firmware studio's window: the top bar with its menus, the explorer, the node's views (Details, Hex, Die; for a
// phone's flash image Contents, and Preview for a file of it), the jobs, log and diagnostics, the status bar; About, the
// palette and the toasts. Files come through the page's own picker and drops where the host hands files over
// (`page_files`), else through the host's dialogs.

import { Settings2Icon } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useStore } from "zustand";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@ngfxe/ui-kit/components/alert-dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from "@ngfxe/ui-kit/components/command";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { MenuItemText } from "@ngfxe/ui-kit/components/dropdown-menu";
import { Spinner } from "@ngfxe/ui-kit/components/form";
import {
  Menubar,
  MenubarCheckboxItem,
  MenubarContent,
  MenubarItem,
  MenubarMenu,
  MenubarRadioGroup,
  MenubarRadioItem,
  MenubarSeparator,
  MenubarShortcut,
  MenubarSub,
  MenubarSubContent,
  MenubarSubTrigger,
  MenubarTrigger,
} from "@ngfxe/ui-kit/components/menubar";
import { PaletteHint } from "@ngfxe/ui-kit/components/palette-hint";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { notify, Toaster } from "@ngfxe/ui-kit/components/sonner";
import { Splitter } from "@ngfxe/ui-kit/components/splitter";
import { MODAL } from "@ngfxe/ui-kit/components/surface";
import { Tabs, TabsList, TabsTrigger } from "@ngfxe/ui-kit/components/tabs";
import { Tip, TooltipProvider } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { AppearanceMenuGroups } from "@ngfxe/brand/appearance";
import { Menu, MenuContent, MenuTrigger } from "@ngfxe/ui-kit/components/menu";
import { ThemeProvider } from "@ngfxe/ui-kit/ThemeProvider";
import { STUDIO, UpdateMenuItems, UpdateNotice } from "@ngfxe/brand/update";
import { REPOSITORY, REPOSITORY_HOST } from "@ngfxe/brand/project";
import { ProductName } from "@ngfxe/brand/wordmark";
import { TextLink } from "@ngfxe/ui-kit/components/text-link";
import { KeyValue, KeyValueList } from "@ngfxe/ui-kit/components/key-value-list";
import { Bottom } from "../features/bottom/Bottom";
import { Explorer } from "../features/explorer/Explorer";
import { aboutFacts } from "../model/about";
import { count, human, lastSegment } from "../model/format";
import { HexView } from "../features/hex/HexView";
import { keyAction, OWNS_KEYS, shortcutText } from "../model/keys";
import { browserPrefs, keptSize } from "../shared/lib/prefs";
import { fileOf } from "../model/phone";
import { TABS, type Tab } from "../model/tabs";
import { can, type StudioState, type StudioStore } from "../store/store";
import { askUpdate, useUpdates } from "../store/updates";
import { Compare } from "../features/compare/Compare";
import { Contents } from "../features/contents/Contents";
import { FilePane } from "../features/contents/FilePane";
import { Details } from "../features/views/Details";
import { Die } from "../features/views/Die";
import { useOpen } from "./useOpen";

const TITLES: Record<Tab, string> = {
  details: "Details",
  contents: "Contents",
  preview: "Preview",
  hex: "Hex",
  die: "Die",
  compare: "Compare",
};

/** The views the selection has: a flash image's contents for what is in one, a preview for a file of one, and no die
 *  view for a part of one that has no map of its own; two images' comparison once there is one. */
function viewsOf(s: Pick<StudioState, "selection" | "files" | "compare">): readonly Tab[] {
  const sel = s.selection;
  const image = sel?.image != null;
  const file = sel ? fileOf(s.files.value, sel.path) : null;
  const mapped = sel?.die.state === "done" || sel?.die.state === "loading";
  return TABS.filter((t) => {
    if (t === "contents") return image;
    if (t === "preview") return file !== null;
    if (t === "compare") return s.compare.state !== "not_asked";
    return t !== "die" || !image || mapped;
  });
}

/** The view shown: the one chosen, or for a selection without it the nearest to it. */
function viewOf(s: Pick<StudioState, "selection" | "files" | "compare" | "tab">): Tab {
  const views = viewsOf(s);
  if (views.includes(s.tab)) return s.tab;
  return s.tab === "preview" && views.includes("contents") ? "contents" : "details";
}

/** Opens the page's files, each sent beside the command. */
function openFiles(store: StudioStore, files: readonly File[]): void {
  if (files.length === 0) return;
  store.getState().send(
    {
      type: "open",
      inputs: files.map((_, i) => ({ file: i })),
    },
    files,
  );
}

/** The Settings menu (an icon button): the appearance items (`@ngfxe/brand/appearance`) and, in the desktop program,
 *  the update check (`@ngfxe/brand/update`). */
/** Settings, as on every ngfxe page: the settings' sign, the kit's menu (an action sheet under a finger) holding the
 *  appearance, then the desktop program's update check. */
function SettingsMenu() {
  const updates = useUpdates();
  return (
    <Menu>
      <Tip tip="Settings">
        <MenuTrigger>
          <Button variant="ghost" size="icon-sm" aria-label="Settings">
            <Settings2Icon />
          </Button>
        </MenuTrigger>
      </Tip>
      <MenuContent title="Settings">
        <AppearanceMenuGroups />
        <UpdateMenuItems status={updates} onAsk={askUpdate} />
      </MenuContent>
    </Menu>
  );
}

/** Why a command that needs a selection is off: no file open yet, or none of the open ones chosen. */
function selectFirst(s: StudioState): string {
  return (s.status?.roots ?? 0) === 0 ? "Open a file first" : "Select one in the explorer first";
}

function Menus({ store, open }: { store: StudioStore; open: () => void }) {
  const s = useStore(store, (st) => st);
  const desktop = can(s, "host_paths");
  const sel = s.selection;
  const bytes = sel?.record.size != null;
  // a greyed command says why on its line (the kit's note)
  const why = selectFirst(s);
  return (
    <Menubar>
      <MenubarMenu>
        <MenubarTrigger>File</MenubarTrigger>
        <MenubarContent>
          <MenubarItem onSelect={open}>
            Open… <MenubarShortcut>{shortcutText("open", desktop)}</MenubarShortcut>
          </MenubarItem>
          {can(s, "die_cache") ? (
            <Submenu
              label="Dies"
              onOpen={() => {
                store.getState().send({ type: "list_cached" });
              }}
            >
              {s.cached.length === 0 ? (
                <MenubarItem disabled>None</MenubarItem>
              ) : (
                s.cached.map((d) => (
                  <MenubarItem
                    key={d.path}
                    title={d.path}
                    onSelect={() => {
                      store.getState().send({ type: "open", inputs: [{ path: d.path }] });
                    }}
                  >
                    {d.build}
                  </MenubarItem>
                ))
              )}
            </Submenu>
          ) : null}
          {can(s, "recent") ? (
            <Submenu label="Open recent">
              {s.recent.length === 0 ? (
                <MenubarItem disabled>None</MenubarItem>
              ) : (
                s.recent.map((p) => (
                  <MenubarItem
                    key={p}
                    onSelect={() => {
                      store.getState().send({ type: "open", inputs: [{ path: p }] });
                    }}
                  >
                    {p}
                  </MenubarItem>
                ))
              )}
            </Submenu>
          ) : null}
          <MenubarItem
            disabled={!bytes}
            onSelect={() => {
              store.getState().exportSelected();
            }}
          >
            <MenuItemText title="Export…" note={bytes ? undefined : sel ? "It holds no bytes of its own" : why} />
            <MenubarShortcut>{shortcutText("export", desktop)}</MenubarShortcut>
          </MenubarItem>
          <MenubarItem
            disabled={!sel}
            onSelect={() => {
              store.getState().closeSelected();
            }}
          >
            <MenuItemText title="Close" note={sel ? undefined : why} />
            <MenubarShortcut>{shortcutText("close", desktop)}</MenubarShortcut>
          </MenubarItem>
          {can(s, "quit") ? (
            <>
              <MenubarSeparator />
              <MenubarItem
                onSelect={() => {
                  store.getState().send({ type: "close_window" });
                }}
              >
                Quit
              </MenubarItem>
            </>
          ) : null}
        </MenubarContent>
      </MenubarMenu>
      <MenubarMenu>
        <MenubarTrigger>View</MenubarTrigger>
        <MenubarContent>
          <MenubarRadioGroup
            value={viewOf(s)}
            onValueChange={(v) => {
              store.getState().setTab(v as Tab);
            }}
          >
            {viewsOf(s).map((t) => (
              <MenubarRadioItem key={t} value={t}>
                {TITLES[t]} <MenubarShortcut>{shortcutText(t, desktop)}</MenubarShortcut>
              </MenubarRadioItem>
            ))}
          </MenubarRadioGroup>
          <MenubarSeparator />
          <MenubarCheckboxItem
            checked={s.hexCols === 32}
            onCheckedChange={(on) => {
              store.getState().setHexCols(on ? 32 : 16);
            }}
          >
            32-byte hex rows
          </MenubarCheckboxItem>
          <MenubarCheckboxItem
            checked={s.bottomShown}
            onCheckedChange={(on) => {
              store.getState().setBottomShown(on);
            }}
          >
            Jobs, log and diagnostics
          </MenubarCheckboxItem>
          <MenubarSeparator />
          <CompareWith store={store} />
        </MenubarContent>
      </MenubarMenu>
      <MenubarMenu>
        <MenubarTrigger>Help</MenubarTrigger>
        <MenubarContent>
          <MenubarItem
            onSelect={() => {
              store.getState().setPalette(true);
            }}
          >
            Commands… <MenubarShortcut>{shortcutText("palette", desktop)}</MenubarShortcut>
          </MenubarItem>
          <MenubarItem
            onSelect={() => {
              store.getState().setDialog({ kind: "about" });
            }}
          >
            About
          </MenubarItem>
        </MenubarContent>
      </MenubarMenu>
    </Menubar>
  );
}

/** *Compare with*: the other flash images open, the selection's held against the one chosen; with none, why. */
function CompareWith({ store }: { store: StudioStore }) {
  const image = useStore(store, (s) => s.selection?.image ?? null);
  const images = useStore(store, (s) => s.images);
  const others = images.filter((i) => i.path !== image);
  if (image === null || others.length === 0)
    return (
      <MenubarItem disabled>
        <MenuItemText
          title="Compare with"
          note={image === null ? "Select a phone's flash image first" : "Open another phone's flash image first"}
        />
      </MenubarItem>
    );
  return (
    <Submenu label="Compare with">
      {others.map((i) => (
        <MenubarItem
          key={i.path}
          title={i.path}
          onSelect={() => {
            store.getState().startCompare(i.path, image);
          }}
        >
          {i.name}
        </MenubarItem>
      ))}
    </Submenu>
  );
}

/** A menu bar submenu that calls `onOpen` as it opens. */
function Submenu({ label, onOpen, children }: { label: string; onOpen?: () => void; children: ReactNode }) {
  return (
    <MenubarSub
      onOpenChange={(o) => {
        if (o) onOpen?.();
      }}
    >
      <MenubarSubTrigger>{label}</MenubarSubTrigger>
      <MenubarSubContent>{children}</MenubarSubContent>
    </MenubarSub>
  );
}

function Centre({ store }: { store: StudioStore }) {
  const tab = useStore(store, viewOf);
  const sel = useStore(store, (s) => s.selection);
  const files = useStore(store, (s) => s.files);
  const compare = useStore(store, (s) => s.compare);
  const views = viewsOf({ selection: sel, files, compare });
  const file = sel ? fileOf(files.value, sel.path) : null;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex min-h-control shrink-0 flex-wrap items-center gap-2 px-3 py-1 hairline-b">
        <Tabs
          value={tab}
          onValueChange={(v) => {
            store.getState().setTab(v as Tab);
          }}
        >
          <TabsList>
            {views.map((t) => (
              <TabsTrigger key={t} value={t}>
                {TITLES[t]}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        {sel ? (
          <>
            {/* a phone's file has its Save… beside its preview */}
            {file !== null && (tab === "contents" || tab === "preview") ? null : (
              <Button
                size="sm"
                variant="outline"
                disabled={sel.record.size === null}
                onClick={() => {
                  store.getState().exportSelected();
                }}
              >
                {file?.path === sel.path ? "Save…" : "Export…"}
              </Button>
            )}
            <Button
              size="sm"
              variant="ghost"
              title={sel.path}
              onClick={() => {
                // what was copied, said once it is (the path its second line); a browser that refuses says so
                const path = sel.path;
                void navigator.clipboard.writeText(path).then(
                  () => notify.success("Path copied", { description: path }),
                  () => notify.error("Path not copied: this browser has no clipboard access here"),
                );
              }}
            >
              Copy path
            </Button>
          </>
        ) : null}
      </div>
      {/* each view, and each file's preview, from its top */}
      <div
        key={tab === "preview" ? `preview ${file?.path ?? ""}` : tab}
        className={cn(
          "@container min-h-0 flex-1 overflow-auto p-3",
          (tab === "hex" || tab === "contents") && "flex flex-col",
        )}
      >
        {tab === "details" ? (
          <Details store={store} />
        ) : tab === "contents" ? (
          <Contents store={store} />
        ) : tab === "preview" ? (
          file ? (
            <div className="mx-auto max-w-3xl">
              <FilePane store={store} file={file} />
            </div>
          ) : null
        ) : tab === "compare" ? (
          <Compare store={store} />
        ) : tab === "hex" ? (
          <HexView store={store} />
        ) : (
          <Die store={store} />
        )}
      </div>
    </div>
  );
}

/** A part of the status bar; `wide`, one a phone's width leaves out, so the rest fit without a scroll across: the
 *  backend (About names it too) and the open's timing. */
type StatusPart = { key: string; node: ReactNode; className?: string; title?: string; wide?: boolean };

function StatusBar({ store }: { store: StudioStore }) {
  const st = useStore(store, (s) => s.status);
  const host = useStore(store, (s) => s.host);
  const parts: StatusPart[] = [
    { key: "b", node: st?.backend ?? host, className: "text-muted-foreground", wide: st !== null },
  ];
  if (st) {
    parts.push({ key: "r", node: `${st.roots} open` });
    if (st.in_flight > 0) {
      parts.push({
        key: "f",
        className: "flex items-center gap-1",
        node: (
          <>
            <Spinner size="note" />
            {count(st.in_flight, "request")}
          </>
        ),
      });
    }
    if (st.running > 0) parts.push({ key: "j", node: `${count(st.running, "job")} running` });
    if (st.last_open_ms !== null) {
      parts.push({
        key: "t",
        node: `Opened in ${Math.round(st.last_open_ms)} ms`,
        className: "text-muted-foreground",
        wide: true,
      });
    }
    if (st.notice !== null) {
      parts.push({ key: "n", node: st.notice, title: st.notice, className: "min-w-0 truncate text-muted-foreground" });
    }
  }
  // a line before each part but the first, and before none where a phone's width leaves out what stands before it
  const first = parts.findIndex((p) => p.wide !== true);
  return (
    <footer
      role="status"
      aria-label="Status"
      className="flex h-chrome-status-bar shrink-0 scroll-fade-x items-center gap-3 overflow-x-auto overflow-y-hidden px-3 pt-0.5 text-note whitespace-nowrap tabular-nums hairline-t select-none"
    >
      {parts.map((p, i) => (
        <span
          key={p.key}
          title={p.title}
          data-wide={p.wide === true ? "" : undefined}
          className={cn(
            i > 0 && "border-l pl-3",
            i > 0 && i === first && "@max-md/studio:border-l-0 @max-md/studio:pl-0",
            p.wide === true && "@max-md/studio:hidden",
            p.className,
          )}
        >
          {p.node}
        </span>
      ))}
    </footer>
  );
}

function Dialogs({ store }: { store: StudioStore }) {
  const d = useStore(store, (s) => s.dialog);
  const s = useStore(store, (st) => st);
  const close = () => {
    store.getState().setDialog(null);
  };
  return (
    <>
      <Dialog open={d?.kind === "about"} onClose={close} title="About the firmware studio">
        <div className="flex flex-col gap-3 text-body">
          {/* a desktop's folder breaks anywhere */}
          <div className="wrap-anywhere">
            <KeyValueList aria-label="About">
              {aboutFacts({
                version: s.version,
                backend: s.status?.backend ?? s.host,
                engine: s.engine
                  ? { version: s.engine.version, formats: s.engine.formats.length, kb: s.engine.kb_digest }
                  : null,
                lines: s.about,
              }).map((f) => (
                <KeyValue key={f.name} label={f.name} mono={f.literal}>
                  {f.value}
                </KeyValue>
              ))}
            </KeyValueList>
          </div>
          <p className="text-muted-foreground">Your files are never uploaded.</p>
          <p className="text-muted-foreground">
            Source on{" "}
            <TextLink href={REPOSITORY} target="_blank" rel="noreferrer">
              {REPOSITORY_HOST}
            </TextLink>{" "}
            (MPL 2.0).
          </p>
        </div>
      </Dialog>
      <AlertDialog open={s.panic !== null}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>The firmware studio stopped working</AlertDialogTitle>
            <AlertDialogDescription>{s.panic ?? ""}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogAction
              onClick={() => {
                window.location.reload();
              }}
            >
              Start again
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function Palette({ store, open }: { store: StudioStore; open: () => void }) {
  const s = useStore(store, (st) => st);
  const desktop = can(s, "host_paths");
  const run = (f: () => void) => () => {
    store.getState().setPalette(false);
    f();
  };
  const sel = s.selection;
  return (
    <CommandDialog
      open={s.palette}
      onOpenChange={(o) => {
        store.getState().setPalette(o);
      }}
      title="Commands"
    >
      <CommandInput placeholder="Type a command…" />
      <CommandList>
        <CommandEmpty>No matches.</CommandEmpty>
        <CommandGroup heading="File">
          <CommandItem onSelect={run(open)}>
            Open… <CommandShortcut>{shortcutText("open", desktop)}</CommandShortcut>
          </CommandItem>
          {sel ? (
            <>
              <CommandItem
                onSelect={run(() => {
                  store.getState().exportSelected();
                })}
              >
                Export… <CommandShortcut>{shortcutText("export", desktop)}</CommandShortcut>
              </CommandItem>
              <CommandItem
                onSelect={run(() => {
                  store.getState().closeSelected();
                })}
              >
                Close <CommandShortcut>{shortcutText("close", desktop)}</CommandShortcut>
              </CommandItem>
            </>
          ) : null}
          {s.recent.map((p) => (
            <CommandItem
              key={p}
              onSelect={run(() => {
                store.getState().send({ type: "open", inputs: [{ path: p }] });
              })}
            >
              {`Open ${lastSegment(p)}`}
            </CommandItem>
          ))}
        </CommandGroup>
        <CommandGroup heading="View">
          {viewsOf(s).map((t) => (
            <CommandItem
              key={t}
              onSelect={run(() => {
                store.getState().setTab(t);
              })}
            >
              {TITLES[t]} <CommandShortcut>{shortcutText(t, desktop)}</CommandShortcut>
            </CommandItem>
          ))}
          <CommandItem
            onSelect={run(() => {
              store.getState().setHexCols(s.hexCols === 32 ? 16 : 32);
            })}
          >
            {s.hexCols === 32 ? "16-byte hex rows" : "32-byte hex rows"}
          </CommandItem>
          <CommandItem
            onSelect={run(() => {
              store.getState().setBottomShown(!s.bottomShown);
            })}
          >
            {s.bottomShown ? "Hide jobs, log and diagnostics" : "Show jobs, log and diagnostics"}
          </CommandItem>
          {sel?.image != null
            ? s.images
                .filter((i) => i.path !== sel.image)
                .map((i) => (
                  <CommandItem
                    key={i.path}
                    value={`Compare with ${i.path}`}
                    onSelect={run(() => {
                      store.getState().startCompare(i.path, sel.image ?? i.path);
                    })}
                  >
                    {`Compare with ${i.name}`}
                  </CommandItem>
                ))
            : null}
        </CommandGroup>
        <CommandGroup heading="Help">
          <CommandItem
            onSelect={run(() => {
              store.getState().setDialog({ kind: "about" });
            })}
          >
            About
          </CommandItem>
        </CommandGroup>
      </CommandList>
    </CommandDialog>
  );
}

/** Toasts for what would pass unseen: a download, an export written, an error. */
function Toasts({ store }: { store: StudioStore }) {
  const mode = useStore(store, (s) => s.mode);
  useEffect(
    () =>
      store.subscribe((s: StudioState, before: StudioState) => {
        if (s.downloaded && s.downloaded !== before.downloaded) {
          notify.success(`Saved ${s.downloaded.name}`, {
            description: `${human(s.downloaded.size)}, in your downloads`,
          });
        }
        if (s.error && s.error !== before.error) notify.error(s.error.message);
        for (const j of s.jobs) {
          const was = before.jobs.find((b) => b.id === j.id);
          if (j.state.kind === "done" && was?.state.kind !== "done" && j.state.written === true) {
            notify.success(j.state.text);
          }
        }
      }),
    [store],
  );
  return <Toaster theme={mode} />;
}

/** The studio in its theme provider, over the store's mode and hue. */
export function StudioApp({ store }: { store: StudioStore }) {
  const mode = useStore(store, (s) => s.mode);
  const hue = useStore(store, (s) => s.hue);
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
      <StudioBody store={store} />
    </ThemeProvider>
  );
}

/** Where the panes' sizes are kept per browser: the explorer beside or over the views, and the bottom panel. */
const PANE_KEYS = {
  explorer: "ngfxe.studio.explorer",
  explorerHigh: "ngfxe.studio.explorer-h",
  bottom: "ngfxe.studio.bottom",
} as const;

function StudioBody({ store }: { store: StudioStore }) {
  const input = useRef<HTMLInputElement>(null);
  const open = useOpen(store, input);
  const bottomShown = useStore(store, (s) => s.bottomShown);
  const palette = useStore(store, (s) => s.palette);
  const pageFiles = useStore(store, (s) => can(s, "page_files"));
  const [left, setLeft] = useState(() => keptSize(PANE_KEYS.explorer, 380, 200, 900));
  const [high, setHigh] = useState(() => keptSize(PANE_KEYS.explorerHigh, 240, 120, 600));
  const [low, setLow] = useState(() => keptSize(PANE_KEYS.bottom, 160, 80, 600));
  const [dragging, setDragging] = useState(false);
  const update = useUpdates();

  // the window's shortcuts, and the tree's keys while nothing else has the keyboard
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const st = store.getState();
      const target = e.target instanceof Element ? e.target : null;
      const owned = st.dialog !== null || st.palette || Boolean(target?.closest(OWNS_KEYS));
      const a = keyAction(e, can(st, "host_paths"), owned);
      if (!a) return;
      e.preventDefault();
      switch (a.kind) {
        case "open":
          open();
          return;
        case "export":
          st.exportSelected();
          return;
        case "close":
          st.closeSelected();
          return;
        case "tab":
          st.setTab(a.tab);
          return;
        case "palette":
          st.setPalette(!st.palette);
          return;
        case "nav":
          st.send({ type: "nav", key: a.key });
          return;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [store, open]);

  return (
    <TooltipProvider>
      <div
        className="@container/studio flex h-dvh flex-col bg-background text-foreground"
        onDragOver={(e) => {
          if (!pageFiles || !e.dataTransfer.types.includes("Files")) return;
          e.preventDefault();
          setDragging(true);
        }}
        onDragLeave={(e) => {
          if (e.currentTarget === e.target) setDragging(false);
        }}
        onDrop={(e) => {
          setDragging(false);
          if (!pageFiles) return;
          e.preventDefault();
          openFiles(store, [...e.dataTransfer.files]);
        }}
      >
        <header className="@container flex h-chrome-top-bar shrink-0 items-center gap-2 px-3 pb-0.5 hairline-b select-none">
          {/* the page's heading; on a phone's width the wordmark alone, the studio's name for screen readers */}
          <h1 className="flex shrink-0">
            <span className="contents @max-xl:hidden">
              <ProductName product="firmware studio" />
            </span>
            <span className="hidden @max-xl:contents">
              <ProductName />
              <span className="sr-only">firmware studio</span>
            </span>
          </h1>
          <Menus store={store} open={open} />
          <div className="ml-auto flex items-center gap-1">
            <PaletteHint
              open={palette}
              onOpen={() => {
                store.getState().setPalette(true);
              }}
            />
            <SettingsMenu />
          </div>
        </header>
        {/* side by side on a desktop's width; below 42 rem the explorer over the views, each layout with its splitter */}
        <div className="flex min-h-0 flex-1 @max-2xl/studio:flex-col">
          <aside
            aria-label="Explorer"
            className="flex min-h-0 w-(--explorer-w) shrink-0 flex-col @max-2xl/studio:h-(--explorer-h) @max-2xl/studio:w-full"
            style={{ "--explorer-w": `${String(left)}px`, "--explorer-h": `${String(high)}px` } as CSSProperties}
          >
            <PanelHeader
              size="sm"
              title={<h2>Explorer</h2>}
              actions={
                <Button size="sm" variant="outline" onClick={open}>
                  Open…
                </Button>
              }
            />
            <div className="min-h-0 flex-1 px-1 pb-1">
              <Explorer store={store} onOpen={open} />
            </div>
          </aside>
          <Splitter
            label="Resize explorer"
            value={left}
            min={200}
            max={900}
            className="@max-2xl/studio:hidden"
            onChange={(v) => {
              setLeft(v);
              browserPrefs.set(PANE_KEYS.explorer, String(v));
            }}
          />
          <Splitter
            label="Resize explorer"
            orientation="horizontal"
            value={high}
            min={120}
            max={600}
            className="hidden @max-2xl/studio:block"
            onChange={(v) => {
              setHigh(v);
              browserPrefs.set(PANE_KEYS.explorerHigh, String(v));
            }}
          />
          <main className="flex min-h-0 min-w-0 flex-1 flex-col">
            <div className="min-h-0 flex-1">
              <Centre store={store} />
            </div>
            {bottomShown ? (
              <>
                <Splitter
                  label="Resize bottom panel"
                  orientation="horizontal"
                  pane="after"
                  value={low}
                  min={80}
                  max={600}
                  onChange={(v) => {
                    setLow(v);
                    browserPrefs.set(PANE_KEYS.bottom, String(v));
                  }}
                />
                <section
                  aria-label="Jobs, log and diagnostics"
                  className="shrink-0 @max-2xl/studio:px-2"
                  style={{ height: low }}
                >
                  <Bottom store={store} />
                </section>
              </>
            ) : null}
          </main>
        </div>
        <StatusBar store={store} />
        <input
          ref={input}
          type="file"
          multiple
          hidden
          id="studio-file"
          aria-label="Open a firmware file"
          data-testid="studio-file"
          onChange={(e) => {
            const files = [...(e.currentTarget.files ?? [])];
            e.currentTarget.value = "";
            openFiles(store, files);
          }}
        />
        {dragging ? (
          <div className="bg-scrim pointer-events-none fixed inset-0 z-(--z-toast) grid place-items-center">
            <p className={cn(MODAL, "px-6 py-4 text-body")}>Drop to open</p>
          </div>
        ) : null}
        <Dialogs store={store} />
        <Palette store={store} open={open} />
        <Toasts store={store} />
        {/* the desktop program's updates, above the status bar */}
        <UpdateNotice status={update} name={STUDIO} onAsk={askUpdate} className="bottom-11" />
      </div>
    </TooltipProvider>
  );
}
