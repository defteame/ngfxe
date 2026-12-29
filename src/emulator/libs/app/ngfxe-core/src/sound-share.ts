// SPDX-License-Identifier: MPL-2.0
// The sound handed to its worklet in shared memory (`WORKLET_SHARE`; the core's `sound_ring::share` says how and why): a
// cross-origin isolated page makes the memory for each sink, gives it to the worklet as the node is made and to the core
// beside the node's port. The worklet reads here what the core wrote: PCM messages (./pcm.ts), one to a slot. The words
// are read and written with `Atomics`, a slot's bytes before the word that says so. A page that may not share memory
// makes none, and the sound comes on the port.

import { WORKLET_SHARE as SHARE } from "./generated/protocol.ts";
import { PCM_HEADER } from "./pcm.ts";

/** The memory for one sink. */
export function soundMemory(): SharedArrayBuffer {
  return new SharedArrayBuffer(SHARE.len);
}

/** Takes the samples of a PCM message: `pcm` from `from` up to `to`, interleaved where `two` channels. */
export type TakesPcm = (pcm: Int16Array, from: number, to: number, two: boolean) => void;

/** The worklet's side. */
export class SoundReader {
  private readonly words: Int32Array;
  private readonly bytes: Uint8Array;
  private readonly pcm: Int16Array;
  private read = 0;
  private messages = 0; // the core's messages taken from the port

  /** From here on the core may write into `memory`. */
  constructor(memory: SharedArrayBuffer) {
    this.words = new Int32Array(memory);
    this.bytes = new Uint8Array(memory);
    this.pcm = new Int16Array(memory);
    Atomics.store(this.words, SHARE.ready, 1);
  }

  /** Gives `take` the sound the core sent before the next message on the port, the oldest first, each slot free again
   *  after it. */
  drain(take: TakesPcm): void {
    const written = Atomics.load(this.words, SHARE.written);
    while (this.read !== written) {
      const at = SHARE.head + (this.read & (SHARE.slots - 1)) * SHARE.slot;
      // a message sent before this sound is still on its way
      if (this.words[at / 4 + 1] !== this.messages) return;
      const message = at + SHARE.slot_head;
      const end = message + (this.words[at / 4] ?? 0);
      take(this.pcm, (message + PCM_HEADER) / 2, end >> 1, this.bytes[message + 1] === 2);
      this.read = (this.read + 1) | 0;
      Atomics.store(this.words, SHARE.read, this.read);
    }
  }

  /** A message of the core's was taken from the port. */
  took(): void {
    this.messages = (this.messages + 1) | 0;
  }
}

/** The reader of what the page gave the worklet; null where it is no such memory. */
export function soundReader(given: unknown): SoundReader | null {
  const shared = typeof SharedArrayBuffer === "function" && given instanceof SharedArrayBuffer;
  return shared && given.byteLength === SHARE.len ? new SoundReader(given) : null;
}
