// SPDX-License-Identifier: MPL-2.0
// A live camera's frames: a `getUserMedia` stream's video as a `CameraSource`. With `MediaStreamTrackProcessor`
// (Chrome, Edge) frames are read from the track itself (a buffer of one, which the browser keeps at the newest);
// otherwise a muted `<video>` plays the stream. A frame the core asks for is drawn onto a canvas (an `OffscreenCanvas`
// where there is one) in the stream's aspect, covering the size asked (the phone's sensor; the core crops and scales
// it as the camera model does; never enlarged), and read back as RGBA, its buffer transferred to the core.

import type { CameraSource, RgbaFrame } from "./api.ts";

/** `MediaStreamTrackProcessor` as far as this module uses it (missing from some lib.dom versions). */
type Processor = new (init: { track: MediaStreamTrack; maxBufferSize?: number }) => {
  readable: ReadableStream<VideoFrame>;
};

/** A 2D context that reads back: an `OffscreenCanvas`'s, else a canvas element's. */
type Ctx2d = OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D;

/** The size a `sw × sh` picture is drawn at to cover `width × height` in its own aspect, never enlarged. */
export function coverSize(sw: number, sh: number, width: number, height: number): [number, number] {
  const s = Math.min(1, Math.max(width / sw, height / sh));
  return [Math.min(sw, Math.max(1, Math.ceil(sw * s))), Math.min(sh, Math.max(1, Math.ceil(sh * s)))];
}

/** A canvas to draw frames on, and its context. */
function canvas2d(): { canvas: OffscreenCanvas | HTMLCanvasElement; ctx: Ctx2d } {
  const canvas =
    typeof OffscreenCanvas !== "undefined" ? new OffscreenCanvas(1, 1) : globalThis.document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) {
    throw new Error("this browser gives no 2D canvas to read a camera's frames with");
  }
  return { canvas, ctx };
}

/** A stream's camera as a `CameraSource`, and its video track (the client listens for its end). */
export async function streamCamera(
  stream: MediaStream,
  name: string | undefined,
): Promise<{ source: CameraSource; track: MediaStreamTrack }> {
  const track = stream.getVideoTracks()[0];
  if (!track) {
    throw new Error("the stream has no video (ask getUserMedia for { video: true })");
  }
  const { canvas, ctx } = canvas2d();
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  const draw = (src: CanvasImageSource, sw: number, sh: number, width: number, height: number): RgbaFrame => {
    const [w, h] = coverSize(sw, sh, width, height);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    ctx.drawImage(src, 0, 0, w, h);
    const img = ctx.getImageData(0, 0, w, h);
    return { width: w, height: h, pixels: img.data.buffer };
  };
  const s = track.getSettings();
  const size = s.width && s.height ? `${s.width} × ${s.height}` : "its own size";
  const rate = s.frameRate ? ` at ${Math.round(s.frameRate)} frames a second` : "";
  const label = name ?? (track.label || "a camera");
  const Mstp = (globalThis as { MediaStreamTrackProcessor?: Processor }).MediaStreamTrackProcessor;
  if (Mstp) {
    const reader = new Mstp({ track, maxBufferSize: 1 }).readable.getReader();
    return {
      track,
      source: {
        name: label,
        description: `${size}${rate}, read from the track (MediaStreamTrackProcessor)`,
        async frame(width, height) {
          const { value, done } = await reader.read();
          if (done) {
            return null;
          }
          try {
            return draw(value, value.displayWidth, value.displayHeight, width, height);
          } finally {
            value.close();
          }
        },
        close() {
          reader.cancel().catch(() => undefined);
        },
      },
    };
  }
  const doc = globalThis.document as Document | undefined;
  if (!doc) {
    throw new Error("no MediaStreamTrackProcessor and no document to play a camera's stream in");
  }
  const video = doc.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.srcObject = stream;
  await video.play();
  return {
    track,
    source: {
      name: label,
      description: `${size}${rate}, played in a video element`,
      // eslint-disable-next-line @typescript-eslint/require-await -- a promise as the interface asks; what the drawing throws is its rejection
      async frame(width, height) {
        if (video.readyState < HTMLMediaElement.HAVE_CURRENT_DATA || video.videoWidth === 0) {
          return null;
        }
        return draw(video, video.videoWidth, video.videoHeight, width, height);
      },
      close() {
        video.pause();
        video.srcObject = null;
      },
    },
  };
}
