// SPDX-License-Identifier: MPL-2.0
// The displays' pictures as a native core sends them (`ngfxe_app_proto::protocol::envelope::desktop`), drawn by the page
// itself: a frame message is `'F'`, 1 or 0 (below), the width and height (u16, little-endian), the display (0 the main
// one), 0, then the pixels, RGBA.
//
// A display's canvas travels with its command, as on the web (an `OffscreenCanvas` the page's own thread draws into, as
// a worker would). A colour display's picture comes at 1× (0) and is drawn at the display's integer scale, nearest
// neighbour, matching the web core's blocks exactly; a monochrome display's comes whole (1), drawn by the core at the
// canvas's own size, and is put as it is. An audio worklet's port is closed (the host plays the sound: `host_audio`).

import type { Envelope } from "@ngfxe/host-web/envelope";

import { FRAME_HEADER, FRAME_TAG } from "./generated/protocol.ts";

/** One of the phone's displays: its canvas and scale, and its newest picture. */
class DisplayPainter {
  canvas: OffscreenCanvas | null = null;
  scale = 1;
  picture: { width: number; height: number; whole: boolean; rgba: Uint8ClampedArray<ArrayBuffer> } | null = null;
  private scratch: OffscreenCanvas | null = null;

  /** The picture drawn into the canvas at its scale (each LCD pixel a `scale × scale` block), or put as it is where the
   *  core drew it whole. */
  paint(): void {
    const c = this.canvas;
    const p = this.picture;
    if (!c || !p) return;
    const s = p.whole ? 1 : this.scale;
    if (c.width !== p.width * s || c.height !== p.height * s) {
      c.width = p.width * s;
      c.height = p.height * s;
    }
    const ctx = c.getContext("2d");
    if (!ctx) return;
    const img = new ImageData(p.rgba, p.width, p.height);
    if (s === 1) {
      ctx.putImageData(img, 0, 0);
      return;
    }
    if (this.scratch?.width !== p.width || this.scratch.height !== p.height) {
      this.scratch = new OffscreenCanvas(p.width, p.height);
    }
    this.scratch.getContext("2d")?.putImageData(img, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(this.scratch, 0, 0, p.width * s, p.height * s);
  }
}

/** The displays' pictures as a native core sends them, each painted into its own canvas (module head). */
export class LcdPainter {
  private readonly displays = new Map<number, DisplayPainter>();

  /** The display `n`'s painter. */
  private of(n: number): DisplayPainter {
    let d = this.displays.get(n);
    if (d === undefined) {
      d = new DisplayPainter();
      this.displays.set(n, d);
    }
    return d;
  }

  /** What travels with a command: a display's canvas and scale; an audio worklet's port is closed. */
  beside(env: Envelope): void {
    // the host plays the sound: a worklet's (or a microphone worklet's) port has nothing to carry here
    env.port?.close();
    const { type, display, scale } = env.command;
    if (type !== "display") return;
    const d = this.of(typeof display === "number" ? display : 0);
    if (env.canvas) d.canvas = env.canvas;
    if (typeof scale === "number") d.scale = Math.max(1, Math.round(scale));
    d.paint();
  }

  /** A frame message: the picture kept and drawn (true); false for bytes that are not a frame. */
  frame(b: Uint8Array): boolean {
    if (b.length < FRAME_HEADER || b[0] !== FRAME_TAG) return false;
    const w = (b[2] ?? 0) | ((b[3] ?? 0) << 8);
    const h = (b[4] ?? 0) | ((b[5] ?? 0) << 8);
    if (w === 0 || h === 0 || b.length < FRAME_HEADER + w * h * 4) return false;
    const rgba = new Uint8ClampedArray(w * h * 4);
    rgba.set(b.subarray(FRAME_HEADER, FRAME_HEADER + w * h * 4));
    const d = this.of(b[6] ?? 0);
    d.picture = { width: w, height: h, whole: b[1] === 1, rgba };
    d.paint();
    return true;
  }

  /** The newest picture's size of the display `n` (tests). */
  pictureSize(n = 0): [number, number] | null {
    const p = this.displays.get(n)?.picture;
    return p ? [p.width, p.height] : null;
  }
}
