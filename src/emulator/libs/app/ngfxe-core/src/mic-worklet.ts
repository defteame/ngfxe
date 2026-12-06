// SPDX-License-Identifier: MPL-2.0
// The live microphone's worklet: its input (a `getUserMedia` stream's source node, mixed down to one channel by the
// node's channel rules: ./mic.ts) is posted on its port as PCM messages (./pcm.ts) of 2048 samples, about 43 ms at
// 48 kHz. The page transferred the node's end of the port to the core, so the sound goes from the audio thread to the
// core's worker, never through the page's main thread; the core resamples it to the phone's 8 kHz (the session's
// steered resampler). Its output is silence. Once it has had input and then has none (the source disconnected, the
// track ended) it stops, and the node can be collected.

import { PCM_HEADER, writePcmHeader } from "./pcm.ts";

// The AudioWorkletGlobalScope's own names (this module runs there, not in a window).
declare const sampleRate: number;
declare abstract class AudioWorkletProcessor {
  readonly port: MessagePort;
  abstract process(
    inputs: Float32Array[][],
    outputs: Float32Array[][],
    parameters: Record<string, Float32Array>,
  ): boolean;
}
declare function registerProcessor(name: string, ctor: new () => AudioWorkletProcessor): void;

/** The processor's name; mic.ts repeats it (it cannot import this module, which only a worklet can run). */
const WORKLET_NAME = "ngfxe-mic";

/** Samples per message, about 43 ms at 48 kHz: the phone queues 60 ms of sound, and each message taken in while it
 *  listens is a replay record (and, when kept, a file), so fewer and larger is better, up to that. */
const CHUNK = 2048;
class NgfxeMic extends AudioWorkletProcessor {
  private readonly chunk = new Int16Array(CHUNK);
  private n = 0;
  private first = 0;
  private heard = false;

  process(inputs: Float32Array[][]): boolean {
    const input = inputs[0]?.[0];
    if (!input) {
      // no input: not yet connected, or gone for good
      return !this.heard;
    }
    this.heard = true;
    // eslint-disable-next-line @typescript-eslint/prefer-for-of -- the audio thread: an indexed loop makes no iterator
    for (let i = 0; i < input.length; i++) {
      // clamped before the store: an Int16Array wraps what it cannot hold
      this.chunk[this.n++] = Math.max(-32768, Math.min(32767, Math.round((input[i] ?? 0) * 32768)));
      if (this.n === CHUNK) {
        this.post();
      }
    }
    return true;
  }

  private post(): void {
    const msg = new ArrayBuffer(PCM_HEADER + this.n * 2);
    writePcmHeader(new DataView(msg), 1, sampleRate, this.first);
    // every platform a browser runs on is little-endian: one view takes the samples (ngfxe-emu-proto's PcmHeader)
    new Int16Array(msg, PCM_HEADER, this.n).set(this.chunk.subarray(0, this.n));
    this.port.postMessage(msg, [msg]);
    this.first += this.n;
    this.n = 0;
  }
}

registerProcessor(WORKLET_NAME, NgfxeMic);
