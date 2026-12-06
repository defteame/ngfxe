// SPDX-License-Identifier: MPL-2.0
// The studio page's store: what the core's events said, and the view's own state (centre view, bottom panel, hex
// width, dialogs). Only the view's preferences are kept per browser: never a reveal, a path or a byte.

import { createStore, type StoreApi } from "zustand/vanilla";

import type {
  CachedDie,
  Capabilities,
  Capability,
  Command,
  DiagnosticDto,
  Event,
  HexWindow,
  JobView,
  Row,
  SelectionView,
  StatusView,
} from "@ngfxe/fw-studio-client";

import { saveDownload } from "@ngfxe/host-web/download";
import { HUE_KEY, applyAppearance, MODE_KEY, readAppearance, type Hue, type Mode } from "@ngfxe/ui-kit/theme";

import { browserPrefs, type Prefs } from "../shared/lib/prefs";

export { browserPrefs, type Prefs };

/** The centre's views. */
export type Tab = "details" | "hex" | "die";
/** The bottom panel's views. */
export type Bottom = "jobs" | "log" | "diagnostics";

/** A dialog over the window. */
export type Dialog = { kind: "reveal"; path: string } | { kind: "export_p2" } | { kind: "about" } | null;

/** What the client must do: send a command (the browser's `File`s beside an `open`). */
interface Sender {
  send(command: Command, files?: readonly File[]): void;
}

/** The log's tail the page keeps, and the diagnostics. */
const LOG_KEEP = 500;
const DIAG_KEEP = 2_000;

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
  /** The hex window. */
  hex: HexWindow | null;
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
  bottom: Bottom;
  bottomShown: boolean;
  hexCols: 16 | 32;
  dialog: Dialog;
  palette: boolean;
  mode: Mode;
  /** The hue chosen; null: none, the theme's own (`--hue-default`). */
  hue: Hue | null;
  // actions
  send(command: Command, files?: readonly File[]): void;
  apply(event: Event, bytes?: ArrayBuffer): void;
  setTab(t: Tab): void;
  setBottom(b: Bottom): void;
  setBottomShown(on: boolean): void;
  setHexCols(c: 16 | 32): void;
  setDialog(d: Dialog): void;
  setPalette(on: boolean): void;
  setMode(m: Mode): void;
  setHue(a: Hue): void;
  /** Exports the selection: asks again first when its unit data are revealed. */
  askExport(): void;
  /** Closes the selection's file. */
  closeSelected(): void;
}

export type StudioStore = StoreApi<StudioState>;

const VIEW_KEY = "ngfxe.studio.view";

/** The view's kept preferences, from their stored text; the defaults when there is none or it does not read. */
export function readView(text: string | null): { tab: Tab; bottom: boolean; hexCols: 16 | 32 } {
  const d = { tab: "details" as Tab, bottom: true, hexCols: 16 as 16 | 32 };
  if (text === null) return d;
  try {
    const v = JSON.parse(text) as Partial<{ tab: unknown; bottom: unknown; hex_cols: unknown }>;
    return {
      tab: v.tab === "hex" || v.tab === "die" || v.tab === "details" ? v.tab : d.tab,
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
  const tab: Tab = asked === "hex" || asked === "die" || asked === "details" ? asked : view.tab;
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
    hex: null,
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
    bottom: "jobs",
    bottomShown: view.bottom,
    hexCols: view.hexCols,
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
        case "hex":
          set({ hex: event.window });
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
          set({ downloaded: { name: event.name, size: bytes?.byteLength ?? 0, at: Date.now() } });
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
    askExport() {
      const s = get().selection;
      if (s?.record.size == null) return;
      if (s.revealed) set({ dialog: { kind: "export_p2" } });
      else sender.send({ type: "export", with_unit_data: false });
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
