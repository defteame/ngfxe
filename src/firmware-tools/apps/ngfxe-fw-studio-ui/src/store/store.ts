// SPDX-License-Identifier: MPL-2.0
// The studio page's store: what the core's events said, and the view's own state (centre view, bottom panel, hex
// width, dialogs). Only the view's preferences are kept per browser: never a path or a byte.

import { createStore, type StoreApi } from "zustand/vanilla";

import type {
  CachedDie,
  Capabilities,
  Capability,
  Command,
  DiagnosticDto,
  Event,
  Fetched,
  HexWindow,
  ImageRef,
  JobView,
  PhoneCompare,
  PhoneFiles,
  PhoneRecords,
  Row,
  SelectionView,
  StatusView,
} from "@ngfxe/fw-studio-client";

import { saveDownload } from "@ngfxe/host-web/download";
import { HUE_KEY, applyAppearance, MODE_KEY, readAppearance, type Hue, type Mode } from "@ngfxe/ui-kit/theme";

import { TABS, type Tab } from "../model/tabs";
import type { TextMode } from "../model/format";
import { browserPrefs, type Prefs } from "../shared/lib/prefs";

export { browserPrefs, type Prefs };

/** What the Contents view lists of a phone's flash image. */
export type ContentsKind = "files" | "records";
/** The bottom panel's views. */
export type Bottom = "jobs" | "log" | "diagnostics";

/** A dialog over the window. */
export type Dialog = { kind: "about" } | null;

/** What the client must do: send a command (the browser's `File`s beside an `open`). */
interface Sender {
  send(command: Command, files?: readonly File[]): void;
}

/** The log's tail the page keeps, and the diagnostics. */
const LOG_KEEP = 500;
const DIAG_KEEP = 2_000;

/** A node's bytes asked for: them, why there are none, or neither while they are on their way. */
interface Got {
  path: string;
  bytes: Blob | null;
  problem: string | null;
}

export interface StudioState {
  /** The core said `ready`. */
  ready: boolean;
  /** The core's version, its backend, its capabilities and its host's lines for About. */
  version: string;
  host: string;
  capabilities: Capability[];
  about: string[];
  /** The engine's capabilities, once known. */
  engine: Capabilities | null;
  /** The tree: rows in total, the window's first row, its rows, a row to bring into view (once). */
  total: number;
  first: number;
  rows: Row[];
  scrollTo: number | null;
  /** The selection. */
  selection: SelectionView | null;
  /** The files and the records of the phone's flash image the selection is in. */
  files: Fetched<PhoneFiles>;
  records: Fetched<PhoneRecords>;
  /** The last file's bytes asked for its preview (none yet: on their way). */
  preview: Got | null;
  /** The phones' flash images open, and two of them held against each other. */
  images: ImageRef[];
  compare: Fetched<PhoneCompare>;
  /** One thing's bytes in each of the two, asked for to be shown side by side. */
  pair: { a: Got | null; b: Got | null } | null;
  /** The hex window, and the last one that moved the position (kept until the hex view has taken it). */
  hex: HexWindow | null;
  jump: HexWindow | null;
  jobs: JobView[];
  log: string[];
  logDropped: number;
  diagnostics: DiagnosticDto[];
  status: StatusView | null;
  recent: string[];
  cached: CachedDie[];
  /** The last download handed to the browser (a toast says it). */
  downloaded: { name: string; size: number; at: number } | null;
  /** The core's last error, and when. */
  error: { message: string; at: number } | null;
  /** The core ended. */
  panic: string | null;
  // the view's own
  tab: Tab;
  contents: ContentsKind;
  bottom: Bottom;
  bottomShown: boolean;
  hexCols: 16 | 32;
  hexText: TextMode;
  dialog: Dialog;
  palette: boolean;
  mode: Mode;
  /** The hue chosen; null: none, the theme's own (`--hue-default`). */
  hue: Hue | null;
  // actions
  send(command: Command, files?: readonly File[]): void;
  apply(event: Event, bytes?: Blob): void;
  setTab(t: Tab): void;
  setContents(c: ContentsKind): void;
  /** Asks for the bytes of a phone's file, for its preview. */
  wantPreview(path: string): void;
  /** Asks for the bytes of one thing in each of two images (null: one has none). */
  wantPair(a: string | null, b: string | null): void;
  /** Holds the image `b` against `a` and shows what differs. */
  startCompare(a: string, b: string): void;
  setBottom(b: Bottom): void;
  setBottomShown(on: boolean): void;
  setHexCols(c: 16 | 32): void;
  setHexText(m: TextMode): void;
  setDialog(d: Dialog): void;
  setPalette(on: boolean): void;
  setMode(m: Mode): void;
  setHue(a: Hue): void;
  /** Exports the selection; a phone's file is saved as the phone named it. */
  exportSelected(): void;
  /** Closes the selection's file. */
  closeSelected(): void;
}

export type StudioStore = StoreApi<StudioState>;

const VIEW_KEY = "ngfxe.studio.view";

const NOTHING = { state: "not_asked", value: null, error: null } as const;

function isTab(v: unknown): v is Tab {
  return TABS.some((t) => t === v);
}

/** The view's kept preferences, from their stored text; the defaults when there is none or it does not read. */
export function readView(text: string | null): { tab: Tab; bottom: boolean; hexCols: 16 | 32 } {
  const d = { tab: "details" as Tab, bottom: true, hexCols: 16 as 16 | 32 };
  if (text === null) return d;
  try {
    const v = JSON.parse(text) as Partial<{ tab: unknown; bottom: unknown; hex_cols: unknown }>;
    return {
      // a comparison is not kept, so neither is its view
      tab: isTab(v.tab) && v.tab !== "compare" ? v.tab : d.tab,
      bottom: typeof v.bottom === "boolean" ? v.bottom : d.bottom,
      hexCols: v.hex_cols === 32 ? 32 : 16,
    };
  } catch {
    return d;
  }
}

/** The mode and hue a page keeps (density and theme are the theme provider's). */
function pick(a: { mode: Mode; hue: Hue | null }): { mode: Mode; hue: Hue | null } {
  return { mode: a.mode, hue: a.hue };
}

/** The store over a client (`sender`) and the page's storage; `search` the page's address (`?tab=hex`). */
export function createStudioStore(sender: Sender, prefs: Prefs = browserPrefs, search = ""): StudioStore {
  const view = readView(prefs.get(VIEW_KEY));
  const asked = new URLSearchParams(search).get("tab");
  const tab: Tab = isTab(asked) ? asked : view.tab;
  const keep = (s: Pick<StudioState, "tab" | "bottomShown" | "hexCols">) => {
    prefs.set(VIEW_KEY, JSON.stringify({ tab: s.tab, bottom: s.bottomShown, hex_cols: s.hexCols }));
  };
  return createStore<StudioState>()((set, get) => ({
    ready: false,
    version: "",
    host: "",
    capabilities: [],
    about: [],
    engine: null,
    total: 0,
    first: 0,
    rows: [],
    scrollTo: null,
    selection: null,
    files: NOTHING,
    records: NOTHING,
    preview: null,
    images: [],
    compare: NOTHING,
    pair: null,
    hex: null,
    jump: null,
    jobs: [],
    log: [],
    logDropped: 0,
    diagnostics: [],
    status: null,
    recent: [],
    cached: [],
    downloaded: null,
    error: null,
    panic: null,
    tab,
    contents: "files",
    bottom: "jobs",
    bottomShown: view.bottom,
    hexCols: view.hexCols,
    hexText: "ascii",
    dialog: null,
    palette: false,
    // the mode and hue are per origin (`@ngfxe/ui-kit/theme`): the emulator's page uses the same two keys
    ...pick(
      readAppearance(
        (key) => prefs.get(key),
        (key, value) => {
          prefs.set(key, value);
        },
      ),
    ),
    send(command, files) {
      sender.send(command, files);
    },
    apply(event, bytes) {
      switch (event.type) {
        case "ready":
          set({
            ready: true,
            version: event.version,
            host: event.host,
            capabilities: event.capabilities,
            about: event.about,
            recent: event.recent,
          });
          return;
        case "engine":
          set({ engine: event.capabilities });
          return;
        case "tree":
          set({ total: event.total, first: event.first, rows: event.rows, scrollTo: event.scroll_to });
          return;
        case "selection":
          set({ selection: event.selection });
          return;
        case "files": {
          // a person's bytes go with their files: closed, or another image chosen
          const p = get().preview;
          const kept = p !== null && event.files.value?.files.some((f) => f.path === p.path) === true;
          set({ files: event.files, preview: kept ? p : null });
          return;
        }
        case "records":
          set({ records: event.records });
          return;
        case "images":
          set({ images: event.images });
          return;
        case "compare":
          // a pair's bytes are of the two images compared: asked for again with the new answer
          set({ compare: event.compare, pair: null });
          return;
        case "file_bytes": {
          const got = { path: event.path, bytes: bytes ?? null, problem: event.problem };
          const { preview, pair } = get();
          if (preview?.path === event.path) set({ preview: got });
          if (pair?.a?.path === event.path || pair?.b?.path === event.path)
            set({
              pair: {
                a: pair.a?.path === event.path ? got : pair.a,
                b: pair.b?.path === event.path ? got : pair.b,
              },
            });
          return;
        }
        case "hex":
          set({ hex: event.window, ...(event.window?.jumped === true ? { jump: event.window } : {}) });
          return;
        case "jobs":
          set({ jobs: event.jobs });
          return;
        case "log": {
          const all = [...get().log, ...event.lines];
          const over = Math.max(0, all.length - LOG_KEEP);
          set({ log: all.slice(over), logDropped: get().logDropped + event.dropped + over });
          return;
        }
        case "diagnostics": {
          const all = [...get().diagnostics, ...event.added];
          set({ diagnostics: all.slice(Math.max(0, all.length - DIAG_KEEP)) });
          return;
        }
        case "status":
          set({ status: event.status });
          return;
        case "cached":
          set({ cached: event.dies });
          return;
        case "recent":
          set({ recent: event.paths });
          return;
        case "download":
          if (bytes) saveDownload(event.name, new Blob([bytes], { type: "application/octet-stream" }));
          set({ downloaded: { name: event.name, size: bytes?.size ?? 0, at: Date.now() } });
          return;
        case "probe":
          return;
        case "error":
          set({ error: { message: event.message, at: Date.now() } });
          return;
        case "panic":
          set({ panic: event.message });
          return;
      }
    },
    setTab(t) {
      set({ tab: t });
      keep(get());
    },
    setContents(c) {
      if (c !== get().contents) set({ contents: c });
    },
    wantPreview(path) {
      set({ preview: { path, bytes: null, problem: null } });
      sender.send({ type: "file_bytes", path });
    },
    wantPair(a, b) {
      const of = (path: string | null) => (path === null ? null : { path, bytes: null, problem: null });
      set({ pair: { a: of(a), b: of(b) } });
      for (const path of [a, b]) if (path !== null) sender.send({ type: "file_bytes", path });
    },
    startCompare(a, b) {
      sender.send({ type: "compare", a, b });
      set({ tab: "compare" });
    },
    setBottom(b) {
      set({ bottom: b, bottomShown: true });
      keep(get());
    },
    setBottomShown(on) {
      set({ bottomShown: on });
      keep(get());
    },
    setHexCols(c) {
      set({ hexCols: c });
      keep(get());
    },
    setHexText(m) {
      set({ hexText: m });
    },
    setDialog(d) {
      set({ dialog: d });
    },
    setPalette(on) {
      set({ palette: on });
    },
    setMode(m) {
      set({ mode: m });
      prefs.set(MODE_KEY, m);
      applyAppearance({ mode: m });
    },
    setHue(a) {
      set({ hue: a });
      prefs.set(HUE_KEY, a);
      applyAppearance({ hue: a });
    },
    exportSelected() {
      const s = get().selection;
      if (s?.record.size == null) return;
      const file = get().files.value?.files.some((f) => f.path === s.path) === true;
      sender.send(file ? { type: "save_file", path: s.path } : { type: "export" });
    },
    closeSelected() {
      const s = get().selection;
      if (s) sender.send({ type: "close", path: s.path });
    },
  }));
}

/** Whether the core's host can do `cap`. */
export function can(s: Pick<StudioState, "capabilities">, cap: Capability): boolean {
  return s.capabilities.includes(cap);
}
