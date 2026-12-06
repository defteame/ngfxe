// SPDX-License-Identifier: MPL-2.0
// The collector's sends: its events queued, and a batch sent at each beat and at once for an error or an unclean end,
// as `text/plain` (no preflight, so a hidden page's send goes) by `fetch` with `keepalive`, in CORS mode with the
// site's cookies (the access code's, which the gateway's gate reads): its answer is read, and a refusal of the edge in
// front of the gateway, which carries CORS but no resource policy, is not blocked by the page's isolation. A page
// being left sends by `navigator.sendBeacon` where it takes it. A batch the gateway or the edge refuses is not sent
// again, nor any after it in the visit. After a busy answer (`429`, with its `Retry-After`) or a failure (the network,
// a gateway away) the sends rest, half a minute and then twice as long after each failure in a row, up to ten
// minutes; the queue is kept. The queue is bounded, its oldest events dropped first.

import { takeBatch, type DiagEvent } from "./wire";

/** Events queued at most: past it, the oldest go. */
export const QUEUE_MAX = 256;

/** The sends' first rest after a failure, ms, and their longest. */
export const REST_MS = 30_000;
export const REST_MAX_MS = 600_000;

/** An answer as the sender reads it (a `Response`'s). */
export interface Answer {
  status: number;
  headers: { get(name: string): string | null };
}

/** How a batch leaves the page (the page's own, or a test's). */
export interface Post {
  beacon?: ((url: string, body: Blob) => boolean) | undefined;
  fetch?: ((url: string, init: RequestInit) => Promise<Answer>) | undefined;
}

/** The sender. */
export class Sender {
  private readonly queue: DiagEvent[] = [];
  private seq = 0;
  private readonly url: string;
  private readonly session: string;
  private readonly post: Post;
  private readonly now: () => number;
  /** Refused: nothing more is sent in this visit. */
  private refused = false;
  /** The sends rest until then (`now`'s ms). */
  private restUntil = -Infinity;
  /** Failures in a row; and the sends' round, so the batches sent together count as one failure. */
  private failures = 0;
  private round = 0;

  constructor(url: string, session: string, post: Post, now: () => number = () => Date.now()) {
    this.url = url;
    this.session = session;
    this.post = post;
    this.now = now;
  }

  /** Queues an event. */
  add(e: DiagEvent): void {
    if (this.refused) return;
    this.queue.push(e);
    if (this.queue.length > QUEUE_MAX) this.queue.splice(0, this.queue.length - QUEUE_MAX);
  }

  /** The events waiting. */
  get waiting(): number {
    return this.queue.length;
  }

  /** Whether the batches were refused: nothing more is sent in this visit. */
  get stopped(): boolean {
    return this.refused;
  }

  /** Sends what is queued, a batch at a time while any is left (each within the gateway's bounds), unless the sends
   *  rest or were refused. `leaving`: the page is being left, so no answer can be read. */
  flush(leaving = false): void {
    if (this.refused || this.now() < this.restUntil) return;
    for (;;) {
      const text = takeBatch(this.session, this.seq, this.queue);
      if (text === null) return;
      this.seq++;
      this.send(text, leaving);
    }
  }

  private send(text: string, leaving: boolean): void {
    if (leaving) {
      try {
        if (this.post.beacon?.(this.url, new Blob([text], { type: "text/plain" }))) return;
      } catch {
        // a beacon refused at once: the fetch below
      }
    }
    const round = this.round;
    try {
      const sent = this.post.fetch?.(this.url, {
        method: "POST",
        body: text,
        keepalive: true,
        credentials: "include",
        mode: "cors",
        headers: { "Content-Type": "text/plain" },
      });
      void sent?.then(
        (a) => {
          this.answered(a, round);
        },
        () => {
          this.answered(null, round);
        },
      );
    } catch {
      this.answered(null, round);
    }
  }

  /** A batch's answer, or null where none came (the network's failure, or an answer the page may not read). */
  private answered(a: Answer | null, round: number): void {
    if (a !== null && a.status >= 200 && a.status < 300) {
      this.failures = 0;
      return;
    }
    // the batches sent with it are answered alike
    if (round !== this.round) return;
    this.round++;
    if (a !== null && a.status >= 400 && a.status < 500 && a.status !== 408 && a.status !== 429) {
      this.refused = true;
      this.queue.length = 0;
      return;
    }
    this.failures++;
    const wait = a?.status === 429 ? Number(a.headers.get("Retry-After")) * 1000 : NaN;
    const rest = Number.isFinite(wait) && wait > 0 ? wait : REST_MS * 2 ** (this.failures - 1);
    this.restUntil = this.now() + Math.min(rest, REST_MAX_MS);
  }
}
