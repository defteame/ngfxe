// SPDX-License-Identifier: MPL-2.0
// The emulator's desktop transport (`docs/architecture/apps.md#the-desktop-app`): `@ngfxe/host-web`'s Tauri transport
// carrying this protocol's envelopes to the core compiled natively (`ngfxe-app-driver`'s `native`, in the
// `ngfxe-desktop` shell), with what is the emulator's own:
//
// - **The blob messages' framing** (an event with its bytes alongside: an imported skin's picture, `skin_file`) and
//   **the displays' pictures** (`ngfxe_app_proto::protocol::envelope::desktop`): a frame message is `'F'`, 1 or 0
//   (below), the width and height (u16, little-endian), the display (0 the main one), 0, then the pixels, RGBA.
// - **What travels with a command on the web**: a display's canvas (an `OffscreenCanvas` the page's own thread draws
//   into, as a worker would). A colour display's picture comes at 1× (0) and is drawn at the display's integer scale,
//   nearest neighbour, matching the web core's blocks exactly; a monochrome display's comes whole (1), drawn by the
//   core at the canvas's own size, and is put as it is. An audio worklet's port is closed (the host plays the sound:
//   `host_audio`).
// - **A message lost on the channel** (host-web's `Inbox`): mostly the LCD's pictures (64 KB each at 1×; the next
//   covers it), a skin's picture (the app asks again, then shows the Generic look: `SKIN_FILE_MS`), or a large event (the
//   library's listing, the opened phone's face, the firmware table, the core's stats; and as they grow, the images'
//   offer, the firmware's files and variants, a phone's snapshots, an import's report). The library is asked for again
//   at once (`refresh`); the stats come with the next; a lost face leaves the phone unshown until it is started again
//   (no command asks for the face); a lost answer leaves its request waiting until the page asks again (a skin's
//   picture alone has its own deadline; the store waits 30 s for a removal's answer). The small events (the status,
//   sent again within 250 ms anyway, the state, notices, log lines, keys, lights, a key map's check) are not at risk.

import { type Envelope, TauriTransport } from "@ngfxe/host-web/tauri";

import { BLOB_HEADER, BLOB_TAG, FRAME_HEADER, FRAME_TAG, PROTOCOL } from "./generated/protocol.ts";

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

/** The displays' pictures as the desktop's core sends them, each painted into its own canvas (module head). */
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

/** The emulator's desktop transport (module head). */
export class DesktopTransport extends TauriTransport {
  /** The displays' pictures, painted. */
  readonly lcd: LcdPainter;

  constructor() {
    const lcd = new LcdPainter();
    super({
      protocol: PROTOCOL,
      blob: { tag: BLOB_TAG, header: BLOB_HEADER },
      bytes: (b) => lcd.frame(b),
      beside: (env) => {
        lcd.beside(env);
      },
      // a message lost: the library is asked for again, so no listing lost with it stays stale (module head)
      lost: () => ({ ask: [{ protocol: PROTOCOL, command: { type: "refresh" } }] }),
    });
    this.lcd = lcd;
  }

  /** The newest picture's size of the display `n` (tests). */
  pictureSize(n = 0): [number, number] | null {
    return this.lcd.pictureSize(n);
  }
}
