// SPDX-License-Identifier: MPL-2.0
// Nothing is lost: the editor's drafts, kept by the core (`Core.skinKeepDraft`) with the new pictures and copies
// (`model/skin-edit/brought.ts`) and the editor's own block (where it was, the mirror, the hidden and locked lists). A
// document is kept a second after it settles, and at once when the page hides or closes, at Back and as the editor
// closes; never during a save. A document back as saved discards its draft; a save takes it (the core's rule). A
// built-in skin's draft is kept under its copy's id. A draft of an older format is discarded, and said. While a keep is
// pending the main store says so (`skinKeeping`), so leaving the page asks first. One tab edits a draft at a time (a
// Web Lock on its id, which another tab can take over).

import { useEffect, useRef, useState } from "react";

import type { SkinDraft, SkinPackage } from "@ngfxe/core";

import type { Axis } from "../../model/skin-edit/axis";
import { broughtSince } from "../../model/skin-edit/brought";
import { viewAt, type SkinDoc, type ViewRef } from "../../model/skin-edit/document";
import { LAYERS, type Layer } from "../../model/skin-edit/pick";
import { viewKey } from "../../model/skin-edit/pictures";
import { offeredId } from "../../model/skin/library";
import { errorText } from "../../shared/lib/text";
import type { AppStore } from "../../store/store";
import { schemaOf, SCHEMA } from "./open";
import { docNow, type Session, type SessionState, type Want } from "./session";
import { manifestText } from "./save";

/** How long a change settles before it is kept, milliseconds. */
export const KEEP_AFTER_MS = 1000;

/** The draft a skin opens with: its own, or for a built-in skin the newest of its unsaved copies'. */
export function draftOf(pkg: Pick<SkinPackage, "id" | "built_in">, drafts: readonly SkinDraft[]): SkinDraft | null {
  if (!pkg.built_in) return drafts.find((d) => d.id === pkg.id) ?? null;
  let newest: SkinDraft | null = null;
  for (const d of drafts) {
    if (d.package === pkg.id && d.id !== pkg.id && (newest === null || d.changed > newest.changed)) newest = d;
  }
  return newest;
}

/** The id a new draft of `pkg` is kept under: its own, or for a built-in skin a new copy's. */
export function newDraftId(
  pkg: Pick<SkinPackage, "id" | "built_in">,
  packages: readonly Pick<SkinPackage, "id">[],
  drafts: readonly Pick<SkinDraft, "id" | "package">[],
): string {
  if (!pkg.built_in) return pkg.id;
  const taken = [...packages.map((p) => p.id), ...drafts.filter((d) => d.package !== pkg.id).map((d) => d.id)];
  return offeredId(pkg.id, taken);
}

/** The months, as a draft's day says them. */
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** When a draft was kept, as the editor says it: `14:02` that day, else `27 Nov, 14:02`. */
export function keptAt(changed: number, now: number): string {
  const at = new Date(changed);
  const today = new Date(now);
  const two = (n: number) => String(n).padStart(2, "0");
  const time = `${two(at.getHours())}:${two(at.getMinutes())}`;
  const sameDay =
    at.getFullYear() === today.getFullYear() && at.getMonth() === today.getMonth() && at.getDate() === today.getDate();
  return sameDay ? time : `${String(at.getDate())} ${MONTHS[at.getMonth()] ?? ""}, ${time}`;
}

/** The editor block's format: a block of another is not read. */
export const BLOCK_FORMAT = 5;

/** A view's key in a block: its look's id and its own key (`silver/front@open`). */
export function viewKeyOf(doc: SkinDoc, at: ViewRef): string | undefined {
  const look = doc.manifest.looks[at.look];
  const v = viewAt(doc, at);
  return look === undefined || v === undefined ? undefined : `${look.id}/${viewKey(v)}`;
}

/** What the block keeps of the mirror: mirror mode, axes set by hand (by `viewKeyOf`), the lock. */
export interface MirrorKept {
  readonly on: boolean;
  readonly axes: Readonly<Record<string, Axis>>;
  readonly locked: boolean;
}

/** The hidden and locked lists, by layer name. */
export interface LayersKept {
  readonly shown: Readonly<Record<Layer, boolean>>;
  readonly locked: Readonly<Record<Layer, boolean>>;
}

/** The editor's own block in a draft (the core never reads it): its format, the look and view shown, the mirror
 *  (`MirrorKept`) and the hidden and locked lists. */
export function editorBlock(
  s: Pick<SessionState, "history" | "view" | "axes" | "axisLocked" | "mirror" | "layers" | "locked">,
): string {
  const doc = docNow(s);
  const look = doc.manifest.looks[s.view.look];
  const view = viewAt(doc, s.view);
  // axes by look id and view key (the session keys them by index)
  const axes: Record<string, Axis> = {};
  for (const [key, held] of Object.entries(s.axes)) {
    if (!held.hand) continue;
    const [l, v] = key.split("/").map(Number);
    const named = l === undefined || v === undefined ? undefined : viewKeyOf(doc, { look: l, view: v });
    if (named !== undefined) axes[named] = held.axis;
  }
  const mirror: MirrorKept = { on: s.mirror, axes, locked: s.axisLocked };
  return JSON.stringify({
    format: BLOCK_FORMAT,
    look: look?.id,
    view: view === undefined ? undefined : viewKey(view),
    mirror,
    hidden: LAYERS.filter((l) => !s.layers[l]),
    locked: LAYERS.filter((l) => s.locked[l]),
  });
}

/** A number, where `v` is one. */
const num = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);

/** An axis as a block writes it, where it is one. */
function axisIn(v: unknown): Axis | undefined {
  if (typeof v !== "object" || v === null) return undefined;
  const { at, dir, keystone, skew = 0 } = v as { at?: unknown; dir?: unknown; keystone?: unknown; skew?: unknown };
  const pair = (p: unknown): p is [number, number] => Array.isArray(p) && p.length === 2 && p.every(num);
  // a draft kept before the skew was carried has none: its axis anchored at the keystone's centre, skew 0
  return pair(at) && pair(dir) && num(keystone) && num(skew) ? { at, dir, keystone, skew } : undefined;
}

/** A block read where it is of this format; null otherwise (the skin then opens as it would). */
function blockOf(block: string | null | undefined): Readonly<Record<string, unknown>> | null {
  if (block === null || block === undefined) return null;
  let v: unknown;
  try {
    v = JSON.parse(block);
  } catch {
    return null;
  }
  if (typeof v !== "object" || v === null || Array.isArray(v)) return null;
  return (v as { format?: unknown }).format === BLOCK_FORMAT ? (v as Record<string, unknown>) : null;
}

/** Why a draft is not read (an older format); null where it is. */
export function draftRefused(manifest: string): string | null {
  const schema = schemaOf(manifest);
  if (schema === SCHEMA) return null;
  return `The draft is from an older ngfxe (${schema === undefined ? "no format" : `\`${schema}\``}): it cannot be read and is discarded.`;
}

export function mirrorKept(block: string | null | undefined): MirrorKept | undefined {
  const b = blockOf(block);
  if (b === null) return undefined;
  const mirror = b.mirror;
  if (typeof mirror !== "object" || mirror === null) return undefined;
  const { on, axes, locked } = mirror as { on?: unknown; axes?: unknown; locked?: unknown };
  const read: Record<string, Axis> = {};
  if (typeof axes === "object" && axes !== null) {
    for (const [key, a] of Object.entries(axes)) {
      const axis = axisIn(a);
      if (axis !== undefined) read[key] = axis;
    }
  }
  return { on: on === true, axes: read, locked: locked === true };
}

export function layersKept(block: string | null | undefined): LayersKept | undefined {
  const b = blockOf(block);
  if (b === null || (b.hidden === undefined && b.locked === undefined)) return undefined;
  const named = (v: unknown): readonly string[] => (Array.isArray(v) ? v.filter((x) => typeof x === "string") : []);
  const [hidden, locked] = [named(b.hidden), named(b.locked)];
  return {
    shown: Object.fromEntries(LAYERS.map((l) => [l, !hidden.includes(l)])) as Record<Layer, boolean>,
    locked: Object.fromEntries(LAYERS.map((l) => [l, locked.includes(l)])) as Record<Layer, boolean>,
  };
}

export function wantOf(block: string | null): Want {
  const b = blockOf(block);
  if (b === null) return {};
  return {
    look: typeof b.look === "string" ? b.look : undefined,
    view: typeof b.view === "string" ? b.view : undefined,
  };
}

export interface Keeper {
  /** Keeps what waits now: null once done, else the core's words. */
  flush(): Promise<string | null>;
  /** Watches the session and the page until the returned function stops it, keeping what waits then. */
  start(): () => void;
  /** Keeps nothing more: another tab took the draft over. */
  drop(): void;
}

/** The keepers, one per session. */
const keepers = new WeakMap<Session, Keeper>();

export function keeperOf(session: Session, store: AppStore): Keeper {
  let k = keepers.get(session);
  if (k === undefined) {
    k = makeKeeper(session, store);
    keepers.set(session, k);
  }
  return k;
}

function makeKeeper(session: Session, store: AppStore): Keeper {
  let timer: ReturnType<typeof setTimeout> | null = null;
  // the editor's block the core keeps with the draft (a resumed draft: the one it was kept with)
  let keptBlock: string | null = session.getState().kept === null ? null : editorBlock(session.getState());
  let writing: Promise<string | null> | null = null;
  let gone = false;
  /** Whether it was dropped (read again after a wait). */
  const dropped = () => gone;
  const said = () => {
    const pending = !gone && (timer !== null || writing !== null);
    if (store.getState().skinKeeping !== pending) store.getState().setSkinKeeping(pending);
  };
  /** One keep: the present document kept, or its draft discarded where it is back as saved. */
  const once = async (): Promise<string | null> => {
    const s = session.getState();
    const doc = docNow(s);
    const block = editorBlock(s);
    if (gone || (doc === s.kept && block === keptBlock)) return null;
    // a save under way: nothing kept (a keep after the save would leave the pre-save document as the draft)
    if (s.save.kind === "saving") return null;
    if (doc === s.saved.doc) {
      if (s.kept !== null) {
        store.getState().discardSkinDraft(s.draft);
        s.keptAs(null);
      }
      return null;
    }
    try {
      await store.getState().keepSkinDraft(s.draft, {
        package: s.pkg.id,
        manifest: manifestText(doc, s.saved.version),
        editor: block,
        ...broughtSince(doc, s.saved.doc),
      });
      if (!dropped()) {
        keptBlock = block;
        session.getState().keptAs(doc);
      }
      return null;
    } catch (e) {
      const w = errorText(e);
      if (!dropped()) session.getState().keepRefused(w);
      return w;
    }
  };
  const flush = async (): Promise<string | null> => {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    // one keep at a time, the latest document's
    while (writing !== null) await writing;
    writing = once();
    said();
    try {
      return await writing;
    } finally {
      writing = null;
      said();
    }
  };
  const later = () => {
    if (gone) return;
    if (timer !== null) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      void flush();
    }, KEEP_AFTER_MS);
    said();
  };
  return {
    flush,
    start() {
      gone = false;
      // a change of the document, the mirror or the lists; a save ended
      const off = session.subscribe((s, before) => {
        const mirrored =
          s.axes !== before.axes ||
          s.axisLocked !== before.axisLocked ||
          s.mirror !== before.mirror ||
          s.layers !== before.layers ||
          s.locked !== before.locked;
        const ended = before.save.kind === "saving" && s.save.kind !== "saving";
        if (docNow(s) !== docNow(before) || mirrored || ended) later();
      });
      const hidden = () => {
        if (document.visibilityState === "hidden") void flush();
      };
      const going = () => {
        if (timer !== null) void flush();
      };
      document.addEventListener("visibilitychange", hidden);
      window.addEventListener("pagehide", going);
      window.addEventListener("beforeunload", going);
      const offClose = store.subscribe((s, before) => {
        if (s.closeAsked && !before.closeAsked) void flush();
      });
      return () => {
        off();
        offClose();
        document.removeEventListener("visibilitychange", hidden);
        window.removeEventListener("pagehide", going);
        window.removeEventListener("beforeunload", going);
        void flush();
      };
    },
    drop() {
      gone = true;
      if (timer !== null) clearTimeout(timer);
      timer = null;
      said();
    },
  };
}

/** Whether this tab holds a draft: asking yet; held; held in another tab; taken over by another tab. */
export type Hold = "asking" | "held" | "elsewhere" | "taken";

/** The Web Lock's name for the draft `id`. */
function lockName(id: string): string {
  return `ngfxe.skin-draft.${id}`;
}

/** The browser's Web Locks, where it has them. */
function lockManager(): LockManager | null {
  return typeof navigator === "object" && "locks" in navigator ? navigator.locks : null;
}

/** No take-over to ask. */
const NONE = () => undefined;

/** This tab's hold on the draft `id` (null: no id yet) and its take-over. `lost` is told at once when another tab
 *  takes the draft. A browser without Web Locks holds every draft. */
export function useDraftLock(id: string | null, lost: () => void): { hold: Hold; takeOver: () => void } {
  const [got, setGot] = useState<{ id: string; asks: number; hold: Exclude<Hold, "asking"> } | null>(null);
  const [asks, setAsks] = useState(0);
  // the editor's own, as it is when told
  const told = useRef(lost);
  useEffect(() => {
    told.current = lost;
  });
  useEffect(() => {
    const locks = lockManager();
    if (id === null || locks === null) return;
    let live = true;
    let release: (() => void) | null = null;
    // asked a moment later: an editor mounted and dropped at once (React's strict mode) asks nothing
    const t = setTimeout(() => {
      locks
        .request(lockName(id), asks > 0 ? { steal: true } : { ifAvailable: true }, (lock) => {
          if (!live) return undefined;
          if (lock === null) {
            setGot({ id, asks, hold: "elsewhere" });
            return undefined;
          }
          setGot({ id, asks, hold: "held" });
          return new Promise<void>((ok) => {
            release = ok;
          });
        })
        .catch((e: unknown) => {
          if (!live) return;
          // taken over by another tab; any other refusal (a page given no locks): held, as without them
          const taken = e instanceof DOMException && e.name === "AbortError";
          if (taken) told.current();
          setGot({ id, asks, hold: taken ? "taken" : "held" });
        });
    }, 0);
    return () => {
      live = false;
      clearTimeout(t);
      release?.();
    };
  }, [id, asks]);
  if (id === null) return { hold: "asking", takeOver: NONE };
  if (lockManager() === null) return { hold: "held", takeOver: NONE };
  return {
    hold: got !== null && got.id === id && got.asks === asks ? got.hold : "asking",
    takeOver: () => {
      setAsks((n) => n + 1);
    },
  };
}
