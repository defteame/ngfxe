// SPDX-License-Identifier: MPL-2.0
// A live microphone's way in: a `getUserMedia` stream's sound through the `ngfxe-mic` AudioWorklet (./mic-worklet.ts,
// bundled by the app's Vite as a worker entry: `?worker&url`). The stream's source node feeds a worklet node, mixed down
// to one channel by the node's channel rules, whose silent output is rendered so it runs in every browser; the node's
// port carries the sound to the core. The client imports this module lazily, when an app attaches a microphone.

import type { MicSource } from "./api.ts";
import workletUrl from "./mic-worklet.ts?worker&url";

/** The processor's name (./mic-worklet.ts registers it). */
const WORKLET_NAME = "ngfxe-mic";

/** A stream's microphone as a `MicSource` and its track, in `context` (default: a context of its own, closed with the
 *  source). A suspended context is asked to resume; one that needs a user gesture waits for the page's. */
export async function streamMic(
  stream: MediaStream,
  context: AudioContext | undefined,
  name: string | undefined,
): Promise<{ source: MicSource; track: MediaStreamTrack }> {
  const track = stream.getAudioTracks()[0];
  if (!track) {
    throw new Error("the stream has no sound (ask getUserMedia for { audio: true })");
  }
  const own = context === undefined;
  const ctx = context ?? new AudioContext();
  try {
    await ctx.audioWorklet.addModule(workletUrl);
    const input = new MediaStreamAudioSourceNode(ctx, { mediaStream: stream });
    const node = new AudioWorkletNode(ctx, WORKLET_NAME, {
      numberOfInputs: 1,
      numberOfOutputs: 1,
      outputChannelCount: [1],
      channelCount: 1,
      channelCountMode: "explicit",
      channelInterpretation: "speakers",
    });
    input.connect(node);
    // silence, rendered: a node the graph pulls runs in every browser
    node.connect(ctx.destination);
    if (ctx.state !== "running") {
      // not awaited: a context that needs a user gesture resumes at the page's next one
      ctx.resume().catch(() => undefined);
    }
    const s = track.getSettings();
    const channels = s.channelCount ? `, ${s.channelCount} channel${s.channelCount === 1 ? "" : "s"}` : "";
    const waits = ctx.state === "running" ? "" : " (the sound waits for a click: its audio context is suspended)";
    const source: MicSource = {
      name: name ?? (track.label || "a microphone"),
      description: `${ctx.sampleRate} Hz${channels}${waits}`,
      port: node.port,
      close: () => {
        input.disconnect();
        node.disconnect();
        if (own) {
          ctx.close().catch(() => undefined);
        }
      },
    };
    return { source, track };
  } catch (e) {
    if (own) {
      ctx.close().catch(() => undefined);
    }
    throw e;
  }
}
