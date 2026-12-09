// SPDX-License-Identifier: MPL-2.0
// The firmware studio's client (`docs/architecture/apps.md#the-firmware-tools-and-their-studio`): the studio protocol's
// commands to the studio's core and its events back, over the studio worker in a browser (./worker.ts, with the
// engine's worker nested in it), the emulator's Tauri transport in the desktop program (`core_start`, `core_post`:
// `@ngfxe/host-web/tauri`, loaded on demand), or a test's endpoint. The types are generated from the Rust
// (`cargo xtask gen ts`: ./generated/studio.ts) and re-exported here.

import { STUDIO_PROTOCOL } from "./generated/studio.ts";
import type { Command, Event } from "./generated/studio.ts";
import { type Endpoint, LazyTransport, type Transport, inDesktop } from "@ngfxe/host-web/transport";

export type * from "./generated/studio.ts";
export {
  INTEGRITY_BADGES,
  OUTCOME_BADGES,
  OUTCOME_NAMES,
  REGION_NAMES,
  STUDIO_PROTOCOL,
  STUDIO_SCHEMA,
  VERDICT_TEXTS,
} from "./generated/studio.ts";

/** What the core sent: an event, and the bytes beside it (a download's, a preview's). */
export type Listener = (event: Event, bytes?: Blob) => void;

/** The desktop channel's messages that are an event with bytes beside it: their first byte (`B`) and their header's
 *  length (`ngfxe-fw-studio`'s `native::core_thread::beside`). */
const BESIDE = { tag: 0x42, header: 8 };

/** How to reach the core. */
export interface StudioOptions {
  /** An endpoint of the caller's (a test's, a `MessagePort`). */
  endpoint?: Endpoint;
  /** A worker of the caller's making, in place of the studio worker. */
  worker?: () => Worker;
}

/** The studio's client. */
export class StudioClient {
  private readonly listeners = new Set<Listener>();
  private readonly endpoint: Endpoint;
  private readonly end: (() => void) | null;
  private closed = false;

  constructor(endpoint: Endpoint, end: (() => void) | null = null) {
    this.endpoint = endpoint;
    this.end = end;
    endpoint.onmessage = (ev: MessageEvent) => {
      this.receive(ev.data);
    };
  }

  private receive(data: unknown): void {
    // the worker's bytes are a buffer, the desktop channel's a blob
    const env = data as { protocol?: number; event?: Event; bytes?: ArrayBuffer; blob?: Blob } | null;
    if (!env || typeof env !== "object" || !env.event) return;
    if (env.protocol !== STUDIO_PROTOCOL) {
      const message = `the core speaks protocol ${String(env.protocol)}, the page ${String(STUDIO_PROTOCOL)}`;
      for (const l of this.listeners) l({ type: "panic", message });
      return;
    }
    const bytes = env.blob ?? (env.bytes === undefined ? undefined : new Blob([env.bytes]));
    for (const l of this.listeners) l(env.event, bytes);
  }

  /** Listens to the core's events; the returned function stops it. */
  on(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  /** Sends a command; the `File`s of an `open` ride beside it (the browser's). */
  send(command: Command, files?: readonly File[]): void {
    if (this.closed) return;
    const message =
      files && files.length > 0
        ? { protocol: STUDIO_PROTOCOL, command, files: [...files] }
        : { protocol: STUDIO_PROTOCOL, command };
    this.endpoint.postMessage(message, []);
  }

  /** Ends the core (a worker terminated, the desktop's core stopped). */
  close(): void {
    this.closed = true;
    this.listeners.clear();
    this.endpoint.onmessage = null;
    this.end?.();
  }
}

/** A message the desktop's channel lost, sent to the page as an `error` in the studio's words; the page shows it,
 *  and its views may lag until the next answer. */
function lostSaid(count: number): { tell: unknown } {
  const event: Event = {
    type: "error",
    message:
      `Lost ${String(count)} message${count === 1 ? "" : "s"} from the studio's core; the view may be out of date. ` +
      "Open, select or scroll to refresh it.",
  };
  return { tell: { protocol: STUDIO_PROTOCOL, event } };
}

/** The studio worker. */
function studioWorker(): Worker {
  return new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name: "ngfxe-fw-studio" });
}

/** Starts the studio's core where the page runs and returns its client. */
export function createStudio(options: StudioOptions = {}): StudioClient {
  if (options.endpoint) return new StudioClient(options.endpoint);
  if (inDesktop()) {
    // the studio's protocol, JSON but for a preview's bytes; a message lost on the channel becomes an error for the page
    // (the studio has no request of its own to ask again)
    const load = (): Promise<Transport> =>
      import("@ngfxe/host-web/tauri").then(
        (m) => new m.TauriTransport({ protocol: STUDIO_PROTOCOL, blob: BESIDE, lost: lostSaid }),
      );
    const t = new LazyTransport(load, STUDIO_PROTOCOL);
    return new StudioClient(t, () => t.close());
  }
  const worker = (options.worker ?? studioWorker)();
  return new StudioClient(worker, () => worker.terminate());
}
