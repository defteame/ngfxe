// SPDX-License-Identifier: MPL-2.0
// An app's own updates, as its page sees them (`ngfxe-update` behind the shells: the emulator's desktop app, the
// firmware studio, the Android app): the state the shell reports (the check on or off, a newer version, the download's
// progress, a staged update, a failure) and what the page asks of it. In a browser there is none (`createUpdates`
// returns null): a web page is always the site's newest.
//
// - The desktop's IPC: `update_watch` (a channel the shell reports each change on; it returns the state now) and
//   `update` (`{ ask }`: the asks below; it returns the state after). Tauri's API is loaded when first called (its chunk
//   is the desktop's alone).
// - The Android shell's, over its port (`./transport.ts`): out, `!update` for the state now, or with an ask's JSON
//   behind it; in, `!answer` to each of them in their order, `+` and the state after it or `-` and why it could not be,
//   and `!update` with the state at each change.
// - The store: the state last reported, and who to tell when it changes (React's `useSyncExternalStore` reads it);
//   an ask's failure as text.
// - The types: the shells' own (`ngfxe-update`'s `Status`, `Phase`, `Manual`, `Ask`), generated with their phases'
//   states (`cargo xtask gen ts`: ./generated/update.ts) and re-exported here.

import { UPDATE_PHASES, UPDATE_RELEASE_PHASES } from "./generated/update.ts";
import type { UpdateAnswer, UpdateAsk, UpdatePhase, UpdateStatus } from "./generated/update.ts";
import { errorText } from "./text.ts";
import { host, onShellWord, tellShell } from "./transport.ts";

export type { UpdateAnswer, UpdateAsk, UpdateManual, UpdatePhase, UpdateStatus } from "./generated/update.ts";

/** The shell's IPC: Tauri's `invoke` and its channels, or the Android shell's port. */
export interface UpdateIpc {
  /** Watches: `tell` each state; the state now. */
  watch(tell: (status: unknown) => void): Promise<unknown>;
  /** Asks; the state after. */
  ask(ask: UpdateAsk): Promise<unknown>;
}

/** Every phase's state, and those of a release (each with its version and page): the Rust's (`gen ts`). */
const PHASES = new Set<string>(UPDATE_PHASES);
const RELEASE_PHASES = new Set<string>(UPDATE_RELEASE_PHASES);
const ANSWERS = new Set<string>(["newest", "none"] satisfies UpdateAnswer[]);

const text = (v: unknown): v is string => typeof v === "string";
const textOrNull = (v: unknown): v is string | null => v === null || typeof v === "string";

/** A value as an update's state, or null when it is not one. */
export function parseStatus(v: unknown): UpdateStatus | null {
  if (typeof v !== "object" || v === null) return null;
  const o = v as Record<string, unknown>;
  if (!textOrNull(o.current) || typeof o.check !== "boolean" || !textOrNull(o.dismissed)) return null;
  if (!textOrNull(o.updated) || !textOrNull(o.failed ?? null)) return null;
  const p = o.phase as Record<string, unknown> | null;
  if (typeof p !== "object" || p === null || !text(p.state) || !PHASES.has(p.state)) return null;
  if (RELEASE_PHASES.has(p.state) && (!text(p.version) || !text(p.page))) return null;
  return {
    current: o.current,
    check: o.check,
    dismissed: o.dismissed,
    updated: o.updated,
    failed: (o.failed ?? null) as string | null,
    answer: ANSWERS.has(o.answer as string) ? (o.answer as UpdateAnswer) : null,
    phase: p as unknown as UpdatePhase,
  };
}

/** The update as the page keeps it. */
export interface Updates {
  /** The state last told; null until the shell has answered. */
  get(): UpdateStatus | null;
  /** `f` told at each change; the way to stop it. */
  subscribe(f: () => void): () => void;
  /** Asks the shell; null, or why it could not be. */
  ask(a: UpdateAsk): Promise<string | null>;
}

/** Tauri's IPC, loaded when first called. */
const tauriIpc: UpdateIpc = {
  watch: async (tell) => {
    const { Channel, invoke } = await import("@tauri-apps/api/core");
    const channel = new Channel<unknown>((m) => {
      tell(typeof m === "string" ? (JSON.parse(m) as unknown) : m);
    });
    return invoke("update_watch", { channel });
  },
  ask: async (ask) => {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke("update", { ask });
  },
};

/** The Android shell's port. */
function androidIpc(): UpdateIpc {
  const waiting: ((said: string) => void)[] = [];
  const asked = async (word: "!update" | `!update ${string}`): Promise<unknown> => {
    const answer = new Promise<string>((ok) => waiting.push(ok));
    tellShell(word);
    const said = await answer;
    if (!said.startsWith("+")) throw new Error(said.slice(1));
    return JSON.parse(said.slice(1));
  };
  return {
    watch: (tell) => {
      onShellWord((word) => {
        if (word.startsWith("!answer ")) waiting.shift()?.(word.slice("!answer ".length));
        else if (word.startsWith("!update ")) tell(JSON.parse(word.slice("!update ".length)));
      });
      return asked("!update");
    },
    ask: (ask) => asked(`!update ${JSON.stringify(ask)}`),
  };
}

/** The IPC of the shell this page is in. */
function shellIpc(): UpdateIpc | null {
  if (host() === "desktop") return tauriIpc;
  return host() === "android" ? androidIpc() : null;
}

/** The update's store over the shell's IPC (`ipc`: tests give their own); null in a browser. */
export function createUpdates(ipc: UpdateIpc | null = shellIpc()): Updates | null {
  if (ipc === null) return null;
  let status: UpdateStatus | null = null;
  const listeners = new Set<() => void>();
  const set = (v: unknown) => {
    const s = parseStatus(v);
    if (s === null) return;
    status = s;
    for (const f of [...listeners]) f();
  };
  ipc.watch(set).then(set, () => undefined);
  return {
    get: () => status,
    subscribe: (f) => {
      listeners.add(f);
      return () => {
        listeners.delete(f);
      };
    },
    ask: async (a) => {
      try {
        set(await ipc.ask(a));
        return null;
      } catch (e) {
        return errorText(e);
      }
    },
  };
}
