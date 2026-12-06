// SPDX-License-Identifier: MPL-2.0
// What the core worker's layers share (./stack.ts puts them in front of the core's module: the pre-built images, the
// firmware table, content, the built-in sounds): the port a layer sits on, the module it wraps, the protocol's command
// in an envelope, a file's SHA-256, and the interposition itself: page messages a layer answers are taken before the
// module sees them and the rest passed on; the module's messages go to the page unless the layer takes them.

import { PROTOCOL } from "../generated/protocol.ts";

/** Where the page's messages come from and the core's go: the worker's scope, a `MessagePort` under Node, a layer. */
export interface Port {
  onmessage: ((ev: MessageEvent) => void) | null;
  postMessage(message: unknown, transfer?: Transferable[]): void;
}

/** A web core's module as its glue exports it (`../../wasm/ngfxe_web_core.d.ts`; the LLE module's is the same) and as
 *  a layer wraps it: `start` starts the core on a port and returns its handle (`H`); the two versions judge a pre-built
 *  image's fit. */
export interface CoreModule<H = unknown> {
  start(port: unknown): H | undefined;
  factory_revision(): number;
  machine_behaviour(): number;
}

/** A command of this protocol, when `data` is its envelope. */
export function commandOf(data: unknown): { type: string; [k: string]: unknown } | null {
  if (typeof data !== "object" || data === null || (data as { protocol?: unknown }).protocol !== PROTOCOL) {
    return null;
  }
  const c = (data as { command?: unknown }).command;
  return typeof c === "object" && c !== null && typeof (c as { type?: unknown }).type === "string"
    ? (c as { type: string })
    : null;
}

/** The SHA-256 of `b`, lower-case hex, by this scope's `crypto.subtle`; null where there is none (a worker of a page
 *  that is not a secure context). */
export async function sha256Of(b: Uint8Array): Promise<string | null> {
  const subtle = (globalThis as { crypto?: { subtle?: SubtleCrypto } }).crypto?.subtle;
  if (subtle === undefined) {
    return null;
  }
  const d = new Uint8Array(await subtle.digest("SHA-256", b as Uint8Array<ArrayBuffer>));
  return Array.from(d, (x) => x.toString(16).padStart(2, "0")).join("");
}

/** A layer between the page and the module (`interpose`): which page messages it takes (true: answered here, never
 *  seen by the module), and which of the module's (true: kept from the page). */
export interface Layer {
  fromPage(data: unknown): boolean;
  fromCore?(message: unknown): boolean;
}

/** Starts the module behind a layer on `outer` (module head) and returns the module's handle. `start` gets the
 *  module's own port and a way to hand the module a message of the layer's own as if the page had sent it; `layer` is
 *  read for each message, so it may be made as the module starts or after (its handle in hand). */
export function interpose<H>(
  outer: Port,
  start: (inner: Port, toModule: (ev: MessageEvent) => void) => H | undefined,
  layer: () => Layer | null,
): H | undefined {
  let module: ((ev: MessageEvent) => void) | null = null;
  const inner: Port = {
    get onmessage() {
      return module;
    },
    set onmessage(f: ((ev: MessageEvent) => void) | null) {
      module = f;
    },
    postMessage(message: unknown, transfer?: Transferable[]) {
      if (!(layer()?.fromCore?.(message) ?? false)) {
        outer.postMessage(message, transfer ?? []);
      }
    },
  };
  const handle = start(inner, (ev) => {
    module?.(ev);
  });
  outer.onmessage = (ev: MessageEvent) => {
    if (!(layer()?.fromPage(ev.data) ?? false)) {
      module?.(ev);
    }
  };
  return handle;
}
