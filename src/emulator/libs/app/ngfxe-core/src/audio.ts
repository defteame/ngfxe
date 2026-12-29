// SPDX-License-Identifier: MPL-2.0
// The sound's way out: the AudioWorklet module (./audio-worklet.ts, bundled by the app's Vite as a worker entry:
// `?worker&url`) loaded into the page's AudioContext, a node of it connected to the destination. Its port goes to the
// core, which gives it the phone's PCM, never through the page. The client imports this module lazily, when an app
// attaches sound, so nothing else depends on the bundler's worker support.

import workletUrl from "./audio-worklet.ts?worker&url";
import { SOUND_RING } from "./generated/protocol.ts";
import type { MotorModel } from "./motor.ts";

/** The processor's name (./audio-worklet.ts registers it; that module can run only in a worklet, so it is not
 *  imported here). */
const WORKLET_NAME = "ngfxe-pcm";

/** A PCM sink node on `context` (the worklet loaded first), its sound (output 0, left and right) connected to `destination` (default:
 *  the context's). `queueMs`: the sound queued after a silence (0 off); `motor`: the model its second output follows
 *  (./motor.ts's `MOTOR_OUTPUT`; none: zeros), which is connected to nothing here; `floorMs`: what a key leaves queued
 *  of a held cushion (left out: the target, the key's sound at once); `memory`: what the core will hand the sound over
 *  in (./sound-share.ts; none: the port). */
export async function sinkNode(
  context: AudioContext,
  destination?: AudioNode,
  queueMs = 0,
  motor?: MotorModel,
  floorMs?: number,
  adaptive?: boolean,
  memory?: SharedArrayBuffer | null,
): Promise<AudioWorkletNode> {
  await context.audioWorklet.addModule(workletUrl);
  const node = new AudioWorkletNode(context, WORKLET_NAME, {
    numberOfInputs: 0,
    numberOfOutputs: 2,
    outputChannelCount: [2, 2],
    parameterData: {
      queue: queueMs / 1000,
      ...(floorMs === undefined ? {} : { floor: floorMs / 1000 }),
      ...(adaptive === undefined ? {} : { adaptive: adaptive ? 1 : 0 }),
    },
    processorOptions: { motor: motor ?? null, memory: memory ?? null },
  });
  node.connect(destination ?? context.destination);
  return node;
}

/** Apply the whole choice. As in the driver, an omitted floor or adaptive flag restores its default. */
export function setSinkQueue(
  node: AudioWorkletNode,
  queueMs: number,
  floorMs: number = SOUND_RING.key_floor_ms,
  adaptive = false,
): void {
  const t = node.context.currentTime;
  node.parameters.get("queue")?.setValueAtTime(queueMs / 1000, t);
  node.parameters.get("floor")?.setValueAtTime(floorMs / 1000, t);
  node.parameters.get("adaptive")?.setValueAtTime(adaptive ? 1 : 0, t);
}
