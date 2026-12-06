// SPDX-License-Identifier: MPL-2.0
// A desktop program's transport (`docs/architecture/apps.md#the-desktop-app`): a protocol's envelopes over Tauri's IPC
// to the core compiled natively into the program's shell (the emulator's desktop app, `ngfxe-app-driver`'s `native` in
// the `ngfxe-desktop` shell, and the firmware studio alike), with the same commands and events as a browser's worker,
// so a client and its page are the same. The protocol is its user's (`TauriOptions`): its version, its blob messages'
// framing, its own binary messages, what travels beside a command on the web and what is asked again when a message is
// lost. Nothing here knows one protocol from another.
//
// - Out: `invoke("core_post", { envelopes })`, the envelopes' JSON in order, one call in flight at a time. What the
//   page sends meanwhile goes with the next call, so the core takes the commands in the order given (a key's press
//   before its release) however the IPC schedules its calls.
// - In: one `Channel`, given at `invoke("core_start", { channel })`: the events' envelopes as JSON, and bytes. A blob
//   message (`TauriOptions.blob`: its tag, three zeros, the envelope's JSON length as u32 little-endian, the JSON in
//   UTF-8, then the bytes) reaches the client as the web's envelope with its `blob`; any other is the protocol's own
//   (`TauriOptions.bytes`: the emulator's LCD pictures). The channel numbers its messages and `Inbox` takes them in
//   that order: one that comes early waits for those before it, but a missing number is waited for `CHANNEL_GAP_MS` at
//   most, then given up and logged on the console, and the stream goes on (`TauriOptions.lost`: what is asked again
//   then).
//   Tauri's channel can silently lose a numbered message: large ones (bytes from 1 KB, JSON from 8 KB) go by their own
//   fetch, which a busy web view may never answer, and Tauri's own `Channel` would then hold every later message for
//   good.
// - The bytes' forms: an `ArrayBuffer` (a small message under 1 KB, evaluated into the page as one; a large one's
//   fetch over the IPC's own protocol, read by `arrayBuffer()`), or an array of numbers. Once a call over the IPC's
//   protocol has failed, Tauri sends every call by `postMessage` for the rest of the page's life, and a large message's
//   bytes then come as their JSON, `[66, 0, …]` (its `ipc/protocol.rs`: a raw answer to the channel's fetch by
//   `format_result`; its `scripts/ipc-protocol.js`: the fallback kept once taken) [W: Tauri 2.12.0's source, from
//   crates.io, read 2026-11-12]. Both are read as bytes, the arrays counted (`stats().arrays`). A message that is
//   neither bytes nor this protocol's envelope is counted and its shape kept (`strange`, `shapes`: never its contents),
//   then handed on unchanged.
// - What travels beside a command on the web (a canvas, a port) is the page's own here: the protocol's side takes it
//   before the command goes (`TauriOptions.beside`).

import { invoke, SERIALIZE_TO_IPC_FN, transformCallback } from "@tauri-apps/api/core";

import { type MessageShape, shapeOf, type Transport, type TransportStats } from "./transport.ts";

/** How many strange messages' shapes are kept (`stats().shapes`: the latest). */
export const SHAPES_KEPT = 16;

/** How long a missing channel message is waited for, while later ones wait, before it is given up, ms: far above a
 *  large message's fetch (milliseconds; a few hundred on a loaded machine), short enough that the phone does not
 *  visibly freeze. */
export const CHANNEL_GAP_MS = 2000;

/** What the channel's callback is given (Tauri's `Channel`'s wire): a message and its number, or the channel's end
 *  (its Rust side dropped) with the number it ends at. */
type Wire = { index: number; message: unknown } | { index: number; end: true };

/**
 * The channel's messages in the order the core sent them, given to `take` one by one: Tauri's own `Channel`'s
 * ordering (a message ahead of its turn kept until those before it have come) with a bound on the wait. A number
 * missing for `gapMs` while later ones wait is given up (`lost`, `onLost`); if it comes after all, it is dropped.
 * Passed to `invoke` as Tauri's `Channel` is (its `__CHANNEL__:` form).
 */
export class Inbox {
  readonly id: number;
  /** The messages given up so far. */
  lost = 0;
  /** Told of each loss: how many messages, and the first's number. */
  onLost: ((count: number, from: number) => void) | null = null;
  private next = 0;
  private readonly early = new Map<number, unknown>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** The number the timer waits for. */
  private waitingFor = -1;
  private endAt: number | null = null;
  private readonly take: (message: unknown) => void;
  private readonly gapMs: number;

  constructor(take: (message: unknown) => void, gapMs: number = CHANNEL_GAP_MS) {
    this.take = take;
    this.gapMs = gapMs;
    this.id = transformCallback<Wire>((w) => {
      this.arrive(w);
    });
  }

  [SERIALIZE_TO_IPC_FN](): string {
    return `__CHANNEL__:${String(this.id)}`;
  }

  toJSON(): string {
    return this[SERIALIZE_TO_IPC_FN]();
  }

  /** A message (or the channel's end) as the callback gives it. */
  arrive(w: Wire): void {
    if ("end" in w) {
      this.endAt = w.index;
      this.flush();
      return;
    }
    // one given up already: the stream has gone past it
    if (w.index < this.next) return;
    this.early.set(w.index, w.message);
    this.flush();
  }

  /** Those whose turn has come, in order; then the wait for the next, where later ones are kept. */
  private flush(): void {
    while (this.early.has(this.next)) {
      const m = this.early.get(this.next);
      this.early.delete(this.next);
      this.next++;
      this.take(m);
    }
    this.wait();
    this.ended();
  }

  private wait(): void {
    // nothing kept, and nothing missing before the channel's end: nothing waited for
    if (this.early.size === 0 && (this.endAt === null || this.next >= this.endAt)) {
      if (this.timer !== null) clearTimeout(this.timer);
      this.timer = null;
      return;
    }
    // the same number still waited for: its time runs on
    if (this.timer !== null && this.waitingFor === this.next) return;
    if (this.timer !== null) clearTimeout(this.timer);
    this.waitingFor = this.next;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.giveUp();
    }, this.gapMs);
  }

  /** The missing numbers given up: the stream goes on from the first that has come (or ends, if those before its end
   *  never came). */
  private giveUp(): void {
    const first = this.early.size > 0 ? Math.min(...this.early.keys()) : (this.endAt ?? this.next);
    const count = first - this.next;
    if (count <= 0) return;
    const from = this.next;
    this.lost += count;
    this.next = first;
    console.warn(
      `ngfxe: lost ${String(count)} of the desktop core's messages, from number ${String(from)}; ` +
        "the page continues without them",
    );
    this.onLost?.(count, from);
    this.flush();
  }

  /** The channel's end reached: its callback let go. */
  private ended(): void {
    if (this.endAt === null || this.next < this.endAt) return;
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    (
      window as unknown as { __TAURI_INTERNALS__?: { unregisterCallback?: (id: number) => void } }
    ).__TAURI_INTERNALS__?.unregisterCallback?.(this.id);
  }
}

/** The envelope as a client posts it: the protocol's version and `command`, its request id where it asks one (`req`,
 *  the core answering with it), and what travels beside it on the web. */
export interface Envelope {
  protocol: number;
  command: { type: string; [k: string]: unknown };
  req?: number;
  canvas?: OffscreenCanvas;
  port?: MessagePort;
}

/** The protocol the transport carries. */
export interface TauriOptions {
  /** The protocol's version: the transport's own messages (its failure, a `panic`) carry it, as does every envelope
   *  that is not strange. */
  protocol: number;
  /** The protocol's blob messages, an event with its bytes beside: their first byte and their header's length (its
   *  last four bytes the JSON's); none: no message is one. */
  blob?: { tag: number; header: number };
  /** The protocol's own binary messages (the emulator's LCD pictures): true where taken, false for one that is not
   *  the protocol's (counted malformed). */
  bytes?: (b: Uint8Array) => boolean;
  /** What travels beside a command on the web, the page's own here: given to the protocol's side before the command
   *  goes. */
  beside?: (envelope: Envelope) => void;
  /** What follows when `count` of the channel's messages are given up: envelopes asked of the core again (`ask`: the
   *  emulator asks for its library) and an envelope given to the client (`tell`: the studio, with nothing to ask
   *  again, sends an `error`). The loss is logged on the console either way. */
  lost?: (count: number) => { ask?: unknown[]; tell?: unknown };
}

/** A desktop program's transport. */
export class TauriTransport implements Transport {
  onmessage: ((ev: MessageEvent) => void) | null = null;
  private readonly started: Promise<unknown>;
  private queue: unknown[] = [];
  private sending = false;
  /** What it counted (`stats`): messages dropped as malformed, posts done, the post on its way (since when, its
   *  envelopes). */
  private malformed = 0;
  private posted = 0;
  /** The core's bytes that came as an array of numbers, read as bytes; the messages neither bytes nor this protocol's
   *  envelope, and the latest of their shapes. */
  private arrays = 0;
  private strange = 0;
  private readonly shapes: MessageShape[] = [];
  private posting: { since: number; envelopes: number } | null = null;
  private closed = false;
  private readonly options: TauriOptions;
  /** The channel's messages, in order. */
  readonly inbox: Inbox;

  constructor(options: TauriOptions) {
    this.options = options;
    const channel = new Inbox((m) => {
      this.receive(m);
    });
    // a number given up: what the protocol asks again
    channel.onLost = (count) => {
      if (this.closed) return;
      const lost = this.options.lost?.(count) ?? {};
      if (lost.tell !== undefined) this.onmessage?.({ data: lost.tell } as MessageEvent);
      if (lost.ask === undefined || lost.ask.length === 0) return;
      this.queue.push(...lost.ask);
      void this.flush();
    };
    this.inbox = channel;
    this.started = invoke("core_start", { channel });
    this.started.catch((e: unknown) => {
      this.fail(`the desktop's core did not start: ${String(e)}`);
    });
  }

  postMessage(message: unknown): void {
    if (this.closed) return;
    const env = message as Envelope;
    this.options.beside?.(env);
    // the request's id goes with its command: the core answers with it
    this.queue.push({
      protocol: env.protocol,
      command: env.command,
      ...(env.req !== undefined ? { req: env.req } : {}),
    });
    void this.flush();
  }

  /** Sends what waits, one call at a time. */
  private async flush(): Promise<void> {
    if (this.sending) return;
    this.sending = true;
    try {
      await this.started;
      while (this.queue.length > 0 && !this.closed) {
        const envelopes = this.queue.splice(0);
        this.posting = { since: performance.now(), envelopes: envelopes.length };
        await invoke("core_post", { envelopes });
        this.posting = null;
        this.posted++;
      }
    } catch (e) {
      this.fail(`sending to the desktop's core failed: ${String(e)}`);
    } finally {
      this.sending = false;
      this.posting = null;
    }
  }

  /** What it counted of its way (`Transport.stats`): passive, read when asked. */
  stats(): TransportStats {
    const p = this.posting;
    return {
      lost: this.inbox.lost,
      malformed: this.malformed,
      posted: this.posted,
      posting: p === null ? null : { ms: Math.round(performance.now() - p.since), envelopes: p.envelopes },
      queued: this.queue.length,
      arrays: this.arrays,
      strange: this.strange,
      shapes: [...this.shapes],
    };
  }

  private receive(m: unknown): void {
    if (this.closed) return;
    const bytes = bytesOf(m);
    if (bytes) {
      if (Array.isArray(m)) this.arrays++;
      const blob = this.options.blob;
      if (blob !== undefined && bytes[0] === blob.tag) this.blob(bytes, blob.header);
      else if (!(this.options.bytes?.(bytes) ?? false)) this.malformed++;
      return;
    }
    // neither bytes nor this protocol's envelope: counted, its shape kept, handed on unchanged (the client reports it)
    if (typeof m !== "object" || m === null || (m as { protocol?: unknown }).protocol !== this.options.protocol) {
      this.strange++;
      this.shapes.push(shapeOf(m));
      if (this.shapes.length > SHAPES_KEPT) this.shapes.shift();
    }
    this.onmessage?.({ data: m } as MessageEvent);
  }

  /** A blob message: the event's envelope, its bytes beside as the web's `blob`. */
  private blob(b: Uint8Array, header: number): void {
    const env = blobEnvelope(b, header);
    if (env === null) {
      // a message too short for what it says it holds, or whose envelope does not read: dropped, counted (`stats`)
      this.malformed++;
      return;
    }
    const blob = new Blob([b.slice(header + env.length)]);
    this.onmessage?.({ data: { ...env.value, blob } } as MessageEvent);
  }

  /** The core is gone: said as a `panic`, which ends the client with the reason. */
  private fail(message: string): void {
    if (this.closed) return;
    this.closed = true;
    this.onmessage?.({ data: { protocol: this.options.protocol, event: { type: "panic", message } } } as MessageEvent);
  }

  close(): void {
    this.closed = true;
    this.queue = [];
  }
}

/** A blob message's envelope (after the tag, three zeros and the JSON's length) and that length, its header `header`
 *  bytes long; null where the message is too short for it or the JSON is no object. */
function blobEnvelope(b: Uint8Array, header: number): { value: object; length: number } | null {
  if (b.length < header) return null;
  const n = ((b[4] ?? 0) | ((b[5] ?? 0) << 8) | ((b[6] ?? 0) << 16) | ((b[7] ?? 0) << 24)) >>> 0;
  if (b.length < header + n) return null;
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder().decode(b.subarray(header, header + n)));
  } catch {
    return null;
  }
  return typeof value === "object" && value !== null ? { value, length: n } : null;
}

/** A channel message's bytes (a frame, a blob) in either form: an `ArrayBuffer` or a view of one, or an array of
 *  numbers each a byte; null for anything else (an event's JSON). */
export function bytesOf(m: unknown): Uint8Array | null {
  if (m instanceof ArrayBuffer) return new Uint8Array(m);
  if (ArrayBuffer.isView(m)) return new Uint8Array(m.buffer, m.byteOffset, m.byteLength);
  if (Array.isArray(m) && m.length > 0 && m.every((x) => Number.isInteger(x) && x >= 0 && x <= 255))
    return Uint8Array.from(m as number[]);
  return null;
}
