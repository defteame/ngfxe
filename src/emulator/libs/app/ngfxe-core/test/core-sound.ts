// SPDX-License-Identifier: MPL-2.0
// The core's side of its sound's sink, as the tests of the worklet need it: a twin of ngfxe-app-driver's `web/sink.rs`
// and of `sound_ring::share::slot`. What it says goes to `post`, the sound into `memory` where it has room.

import { WORKLET_SHARE as SHARE } from "../src/generated/protocol.ts";

export class CoreSound {
  /** The messages posted, and the sound handed over in memory. */
  posted = 0;
  written = 0;
  private readonly memory: SharedArrayBuffer | null;
  private readonly post: (data: unknown) => void;

  constructor(memory: SharedArrayBuffer | null, post: (data: unknown) => void) {
    this.memory = memory;
    this.post = post;
  }

  say(what: unknown): void {
    this.posted++; // before the worklet takes it, which these tests' `post` does at once
    this.post(what);
  }

  sound(pcm: ArrayBuffer): void {
    if (!this.put(new Uint8Array(pcm))) this.say(pcm);
  }

  private put(pcm: Uint8Array): boolean {
    if (this.memory === null) return false;
    const words = new Int32Array(this.memory);
    const free = this.written - Atomics.load(words, SHARE.read) < SHARE.slots;
    if (!free || pcm.length > SHARE.slot - SHARE.slot_head || Atomics.load(words, SHARE.ready) !== 1) return false;
    const at = SHARE.head + (this.written % SHARE.slots) * SHARE.slot;
    words[at / 4] = pcm.length;
    words[at / 4 + 1] = this.posted;
    new Uint8Array(this.memory).set(pcm, at + SHARE.slot_head);
    this.written++;
    Atomics.store(words, SHARE.written, this.written);
    return true;
  }
}
