// SPDX-License-Identifier: MPL-2.0
// The transports (`docs/architecture/apps.md#the-web-app`): a client reaches its core through an `Endpoint` (its
// protocol's envelopes out, the core's back through `onmessage`), whatever the protocol (the emulator's, the firmware
// studio's). In a browser that is the core's worker; in a desktop program (the same page in the system's web view) it
// is Tauri's IPC to the native core (./tauri.ts), in the Android app its shell's port (./android.ts), each loaded on
// demand, so a browser never fetches it. The client picks it (`@ngfxe/core`'s `createCore`, the studio's
// `createStudio`), never the page.

import { errorText } from "./text.ts";

/** A port to a core: a `Worker`, a `MessagePort` (the browser's or Node's). */
export interface Endpoint {
  postMessage(message: unknown, transfer: Transferable[]): void;
  onmessage: ((ev: MessageEvent) => void) | null;
}

/** A way to a core: an `Endpoint` that may also be ended (a worker terminated, the desktop's core stopped). */
export interface Transport extends Endpoint {
  /** Ends it. */
  close?(): void;
  /** What it counted on its way (the desktop's: `./tauri.ts`), for a diagnosis; null where it counts nothing. */
  stats?(): TransportStats | null;
}

/** What a transport counted on its way to the core, for a diagnosis: the core's messages it gave up waiting for (the
 *  channel's lost numbers), those it dropped as malformed, the page's messages posted, the post in flight (for how
 *  long, ms, and how many envelopes) and the envelopes queued behind it; where it has them, the core's bytes that came
 *  as an array of numbers (`arrays`) and the core's messages that were neither bytes nor this protocol's envelope
 *  (`strange`), the latest of them by their shape alone (`shapes`). */
export interface TransportStats {
  lost: number;
  malformed: number;
  posted: number;
  posting: { ms: number; envelopes: number } | null;
  queued: number;
  arrays?: number;
  strange?: number;
  shapes?: MessageShape[];
}

/** A message's shape, never its contents: its `typeof`, its constructor's name, whether an array, its length (an
 *  array's, a string's, a buffer's bytes), an object's keys (the first twelve, by name), and an array's first eight
 *  elements where they are numbers (a byte message's tag and header). */
export interface MessageShape {
  type: string;
  ctor: string | null;
  array: boolean;
  length: number | null;
  keys: string[] | null;
  head: number[] | null;
}

/** `m`'s shape (`MessageShape`). */
export function shapeOf(m: unknown): MessageShape {
  const array = Array.isArray(m);
  const o = typeof m === "object" && m !== null ? (m as { constructor?: { name?: unknown } }) : null;
  const ctor = o !== null && typeof o.constructor?.name === "string" ? o.constructor.name : null;
  let length: number | null = null;
  if (Array.isArray(m)) length = m.length;
  else if (typeof m === "string") length = m.length;
  else if (m instanceof ArrayBuffer) length = m.byteLength;
  else if (ArrayBuffer.isView(m)) length = m.byteLength;
  const keys = o !== null && !array ? Object.keys(o).slice(0, 12) : null;
  const first: unknown[] | null = Array.isArray(m) ? (m as unknown[]).slice(0, 8) : null;
  const head = first?.every((x): x is number => typeof x === "number") ? first : null;
  return { type: typeof m, ctor, array, length, keys, head };
}

/** Where a page runs: a browser, a desktop program's window, the Android app. */
export type Host = "browser" | "desktop" | "android";

/** The name of the Android shell's port to its native core, on the page where the app runs one (`./android.ts`). */
export const ANDROID_CORE = "ngfxeCore";

/** The name of the Android shell's own port, on every page the app shows. */
export const ANDROID_SHELL = "ngfxeShell";

/** A word of the page's to the app's shell: whether Android's own bars (its status bar, its navigation bar) are away;
 *  whom Android's Back is for, the page or Android itself, which puts the app away; whether the device's screen stays on
 *  by itself; how the app's updates stand, or an ask of them as JSON (`./update.ts`). */
export type ShellWord =
  | "!bars away"
  | "!bars there"
  | "!back page"
  | "!back away"
  | "!screen on"
  | "!screen off"
  | "!update"
  | `!update ${string}`;

/** The Android shell's own port, as the page has it. */
interface ShellPort {
  postMessage(message: ShellWord | ArrayBuffer): void;
  onmessage: ((ev: { data: unknown }) => void) | null;
}

function shellPort(): ShellPort | null {
  return ((globalThis as Record<string, unknown>)[ANDROID_SHELL] as ShellPort | undefined) ?? null;
}

/** Says `word` to the Android app's shell; to nobody elsewhere. */
export function tellShell(word: ShellWord): void {
  shellPort()?.postMessage(word);
}

/** Gives the Android app's shell a file for a place the person chooses in Android's own picker: the name's length in
 *  four bytes, the highest first, the name (UTF-8), what the file holds. */
export async function shellSaves(name: string, file: Blob): Promise<void> {
  const called = new TextEncoder().encode(name);
  const length = new DataView(new ArrayBuffer(4));
  length.setUint32(0, called.length);
  shellPort()?.postMessage(await new Blob([length, called, file]).arrayBuffer());
}

/** Who hears a shell's words: its port has one listener. */
const hearers = new WeakMap<ShellPort, Set<(word: string) => void>>();

/** Calls `f` with each word of the Android shell's; answers its removal. */
export function onShellWord(f: (word: string) => void): () => void {
  const port = shellPort();
  if (port === null) return () => undefined;
  const all = hearers.get(port) ?? new Set();
  hearers.set(port, all);
  all.add(f);
  port.onmessage = ({ data }) => {
    if (typeof data === "string") for (const hear of [...all]) hear(data);
  };
  return () => {
    all.delete(f);
  };
}

/** Calls `f` at each Back the shell hands to the page (`!back`); answers its removal. */
export function onShellBack(f: () => void): () => void {
  return onShellWord((word) => {
    if (word === "!back") f();
  });
}

/** Where this page runs, by what its host puts on it: Tauri's IPC, the Android shell's port. */
export function host(): Host {
  if (typeof globalThis !== "object") return "browser";
  if ("__TAURI_INTERNALS__" in globalThis) return "desktop";
  return ANDROID_SHELL in globalThis ? "android" : "browser";
}

/** Whether this page runs in the desktop app's web view: its look, its words and its shell's answers. */
export function inDesktop(): boolean {
  return host() === "desktop";
}

/** Whether this page's core is its host's own, compiled natively (the desktop app's; the Android app's where it runs
 *  one), and not a module the page loads: who keeps the phones, the registries and the sounds, decodes the pictures
 *  and draws the screen. */
export function nativeCore(): boolean {
  return inDesktop() || (host() === "android" && ANDROID_CORE in globalThis);
}

/**
 * A transport whose real one is loaded later (its own chunk): the page's messages wait, in order, until it is there;
 * the core's arrive at `onmessage` from then on. A load that fails is reported as a `panic`, so the client ends the
 * core with the reason rather than waiting for `ready` forever. `whose`: the core in its words.
 */
export class LazyTransport implements Transport {
  onmessage: ((ev: MessageEvent) => void) | null = null;
  private real: Transport | null = null;
  private waiting: { message: unknown; transfer: Transferable[] }[] = [];
  private closed = false;

  constructor(load: () => Promise<Transport>, protocol: number, whose = "the desktop's core") {
    load().then(
      (t) => {
        if (this.closed) {
          t.close?.();
          return;
        }
        this.real = t;
        t.onmessage = (ev) => this.onmessage?.(ev);
        for (const m of this.waiting.splice(0)) t.postMessage(m.message, m.transfer);
      },
      (e: unknown) => {
        const message = `${whose} did not start: ${errorText(e)}`;
        this.onmessage?.({ data: { protocol, event: { type: "panic", message } } } as MessageEvent);
      },
    );
  }

  postMessage(message: unknown, transfer: Transferable[]): void {
    if (this.real) this.real.postMessage(message, transfer);
    else this.waiting.push({ message, transfer });
  }

  stats(): TransportStats | null {
    return this.real?.stats?.() ?? null;
  }

  close(): void {
    this.closed = true;
    this.waiting = [];
    this.real?.close?.();
  }
}
