// SPDX-License-Identifier: MPL-2.0
// Live sources as a client holds them: a camera attached answers the core's asks (`need_frame`) with its newest frame,
// 15 a second at most, one frame in flight; a microphone attached is a port the core reads. Either ends once —
// detached, replaced, its stream ended, failed, or the core gone — and says why. The client (./client.ts) and the mock
// (./mock/) share them; a stream becomes a source in ./camera.ts and ./mic.ts.

import { errorText } from "@ngfxe/host-web/text";

import type { CameraSource, LiveOptions, LiveSource, MicSource, RgbaFrame } from "./api.ts";

/** The frames' pace: 15 a second at most (the desktop's rule, and the sensor's). */
export const FRAME_MS = 1000 / 15;

/** A source that is a stream (duck-typed: a `MediaStream` of another realm is one too). */
export function isStream(x: unknown): x is MediaStream {
  return typeof x === "object" && x !== null && typeof (x as MediaStream).getTracks === "function";
}

/** The page's clock, milliseconds. */
function now(): number {
  // a scope with no `performance` (the types say there is always one) keeps the wall clock
  return (globalThis as { performance?: { now(): number } }).performance?.now() ?? Date.now();
}

/** What a live link does when it ends and was the one attached: tell the core. */
type OnEnd = (why: string) => void;

/** A live source attached (the camera's and the microphone's common half). */
abstract class Link implements LiveSource {
  readonly name: string;
  readonly description: string;
  frames = 0;
  readonly ended: Promise<string>;
  protected over = false;
  private endWith: (why: string) => void = () => undefined;
  private readonly closeSource: () => void;
  private readonly onEnd: OnEnd;

  constructor(name: string, description: string, closeSource: () => void, onEnd: OnEnd) {
    this.name = name;
    this.description = description;
    this.closeSource = closeSource;
    this.onEnd = onEnd;
    this.ended = new Promise((ok) => {
      this.endWith = ok;
    });
  }

  detach(): void {
    this.finish("detached", true);
  }

  /** Ends it once: the source closed, the core told when `tell` (a newer source replacing it tells the core itself). */
  finish(why: string, tell: boolean): void {
    if (this.over) {
      return;
    }
    this.over = true;
    this.stop();
    try {
      this.closeSource();
    } catch {
      // a source that fails to close is closed as far as this link goes
    }
    if (tell) {
      this.onEnd(why);
    }
    this.endWith(why);
  }

  /** The link's own work stopped (timers). */
  protected stop(): void {
    // a link with no work of its own has nothing to stop
  }
}

/** A camera attached: the core's asks answered with frames, 15 a second at most. */
export class CameraLink extends Link {
  private readonly source: CameraSource;
  private readonly sendFrame: (f: RgbaFrame) => void;
  private want: { width: number; height: number } | null = null;
  private busy = false;
  private last = -Infinity;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(source: CameraSource, options: LiveOptions, sendFrame: (f: RgbaFrame) => void, onEnd: OnEnd) {
    super(options.name ?? source.name, source.description ?? "", () => source.close?.(), onEnd);
    this.source = source;
    this.sendFrame = sendFrame;
  }

  /** The core asks for a frame covering `width × height`: the newest, once the pace allows. */
  ask(width: number, height: number): void {
    if (this.over) {
      return;
    }
    this.want = { width, height };
    this.pump();
  }

  protected override stop(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    this.want = null;
  }

  private later(ms: number): void {
    this.timer ??= setTimeout(() => {
      this.timer = null;
      this.pump();
    }, ms);
  }

  private pump(): void {
    if (this.over || this.busy || this.want === null || this.timer !== null) {
      return;
    }
    const wait = FRAME_MS - (now() - this.last);
    if (wait > 0) {
      this.later(wait);
      return;
    }
    const want = this.want;
    this.want = null;
    this.busy = true;
    this.source.frame(want.width, want.height).then(
      (f) => {
        this.busy = false;
        if (this.over) {
          return;
        }
        if (f === null) {
          // no frame yet (the stream still starting): asked again at the pace
          this.want ??= want;
          this.last = now();
          this.later(FRAME_MS);
          return;
        }
        if (f.width < 1 || f.height < 1 || f.pixels.byteLength !== f.width * f.height * 4) {
          this.finish(`the camera gave a frame of ${f.width} × ${f.height} in ${f.pixels.byteLength} bytes`, true);
          return;
        }
        this.last = now();
        this.frames++;
        this.sendFrame(f);
        this.pump();
      },
      (e: unknown) => {
        this.busy = false;
        this.finish(`the camera failed: ${errorText(e)}`, true);
      },
    );
  }
}

/** A microphone attached: its port is the core's, and nothing here runs. */
export class MicLink extends Link {
  constructor(source: MicSource, options: LiveOptions, onEnd: OnEnd) {
    super(options.name ?? source.name, source.description ?? "", () => source.close?.(), onEnd);
  }
}

/** Ends `link` when its stream's track ends (unplugged, the permission withdrawn). */
export function endsWith(link: CameraLink | MicLink, track: MediaStreamTrack | undefined, what: string): void {
  track?.addEventListener(
    "ended",
    () => link.finish(`the ${what}'s stream ended (unplugged, or its permission withdrawn)`, true),
    { once: true },
  );
}
