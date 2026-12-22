// SPDX-License-Identifier: MPL-2.0
// The Android app's transport (`docs/architecture/apps.md#the-android-app`): a protocol's envelopes over the port the
// app's shell gives its page (`WebViewCompat.addWebMessageListener`) to the core compiled natively into the app, with
// the same commands and events as a browser's worker. Nothing here knows one protocol from another.
//
// - Out: `!start` first, which starts a core for this page and ends an earlier page's; then each envelope's JSON as a
//   message of its own, in order. What the page sends before the core runs waits for the shell's `!started`.
// - In: an event's envelope as its JSON, a long one as that text's UTF-8 bytes (long strings are slow on this way,
//   bytes are not); other bytes, which are a blob message (`AndroidOptions.blob`) or the protocol's own
//   (`AndroidOptions.bytes`: the emulator's LCD pictures); and the shell's words, which start with `!`: `!started`, or
//   `!refused` and why.
// - The pictures' way holds one at a time: `!painted` is said once a picture is drawn, and only then the shell sends
//   the newest, so a page that was busy draws one and not all it missed.
//
// The port keeps the order and loses nothing while its page is there, so nothing is numbered, batched or asked again.

import { blobEvent, type Envelope } from "./envelope.ts";
import { errorText } from "./text.ts";
import { ANDROID_CORE, type Transport, type TransportStats } from "./transport.ts";

/** The first byte of an envelope's JSON: `{`. */
const OPEN_BRACE = 0x7b;

/** The port the shell puts on its page (`WebMessageListener`'s object). */
export interface AndroidPort {
  postMessage(message: string): void;
  onmessage: ((ev: MessageEvent) => void) | null;
}

/** The protocol the transport carries. */
export interface AndroidOptions {
  /** Its version: the transport's own message (its failure, a `panic`) carries it. */
  protocol: number;
  /** Its blob messages, an event with its bytes beside: their first byte and their header's length. */
  blob: { tag: number; header: number };
  /** Its own binary messages (the emulator's LCD pictures), drawn when it returns: false for one that is not the
   *  protocol's (counted malformed). */
  bytes: (b: Uint8Array) => boolean;
  /** What travels beside a command on the web, the page's own here: given to the protocol's side before the command
   *  goes. */
  beside: (envelope: Envelope) => void;
}

/** The Android app's transport (module head). */
export class AndroidTransport implements Transport {
  onmessage: ((ev: MessageEvent) => void) | null = null;
  private readonly options: AndroidOptions;
  private readonly port: AndroidPort;
  /** What the page sent before the core ran; null once it does. */
  private waiting: string[] | null = [];
  private closed = false;
  private posted = 0;
  private malformed = 0;

  constructor(options: AndroidOptions, port: AndroidPort = shellPort()) {
    this.options = options;
    this.port = port;
    port.onmessage = (ev) => {
      this.receive(ev.data);
    };
    port.postMessage("!start");
  }

  postMessage(message: unknown): void {
    if (this.closed) return;
    const env = message as Envelope;
    this.options.beside(env);
    // the request's id goes with its command: the core answers with it
    const text = JSON.stringify({
      protocol: env.protocol,
      command: env.command,
      ...(env.req !== undefined ? { req: env.req } : {}),
    });
    if (this.waiting === null) this.send(text);
    else this.waiting.push(text);
  }

  /** What it counted of its way (`Transport.stats`): the port itself says nothing of a loss. */
  stats(): TransportStats {
    return {
      lost: 0,
      malformed: this.malformed,
      posted: this.posted,
      posting: null,
      queued: this.waiting?.length ?? 0,
    };
  }

  close(): void {
    this.closed = true;
    this.waiting = null;
    this.port.onmessage = null;
  }

  private send(text: string): void {
    this.port.postMessage(text);
    this.posted++;
  }

  private receive(m: unknown): void {
    if (this.closed) return;
    if (m instanceof ArrayBuffer) this.bytes(new Uint8Array(m));
    else if (typeof m !== "string") this.malformed++;
    else if (m.startsWith("!")) this.said(m);
    else this.event(m);
  }

  /** The shell's own words. */
  private said(m: string): void {
    if (m === "!started") {
      const waiting = this.waiting ?? [];
      this.waiting = null;
      for (const text of waiting) this.send(text);
    } else if (m.startsWith("!refused")) {
      this.fail(`the app's core did not start: ${m.slice("!refused".length).trim()}`);
    } else {
      this.malformed++;
    }
  }

  private event(json: string): void {
    let data: unknown;
    try {
      data = JSON.parse(json);
    } catch (e) {
      this.malformed++;
      console.warn(`ngfxe: an event of the app's core does not read: ${errorText(e)}`);
      return;
    }
    this.onmessage?.({ data } as MessageEvent);
  }

  private bytes(b: Uint8Array): void {
    const { tag, header } = this.options.blob;
    if (b[0] === OPEN_BRACE) {
      this.event(new TextDecoder().decode(b));
      return;
    }
    if (b[0] !== tag) {
      if (!this.options.bytes(b)) this.malformed++;
      this.port.postMessage("!painted");
      return;
    }
    const event = blobEvent(b, header);
    if (event === null) this.malformed++;
    else this.onmessage?.({ data: event } as MessageEvent);
  }

  /** The core is not there: said as a `panic`, which ends the client with the reason. */
  private fail(message: string): void {
    this.close();
    this.onmessage?.({ data: { protocol: this.options.protocol, event: { type: "panic", message } } } as MessageEvent);
  }
}

/** The port the shell gave this page. */
function shellPort(): AndroidPort {
  const port = (globalThis as Record<string, unknown>)[ANDROID_CORE];
  if (port === undefined) throw new Error("this page is not the Android app's");
  return port as AndroidPort;
}
