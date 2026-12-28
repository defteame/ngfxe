// SPDX-License-Identifier: MPL-2.0
// Wave messaging, illustrated: the dialog the Phone menu opens on a phone with a functional cover's contacts (the
// 3220's Fun Shell). A text, and the air where the cover's twelve LEDs swing (dragged by a pointer, ← or → held, or
// this device's own motion where offered), each column lit where it belongs and the light left behind as a long
// exposure keeps it; or the still, the default under reduced motion (nothing moves or flashes). Said to be the
// emulator's illustration: on a real cover its own processor and application draw the message, neither in the phone's
// firmware (`../../../model/status/wave.ts`).
//
// The strip is the Fun Shell's own: where a skin view shows the cover's back with its twelve LEDs placed, the air
// swings that strip cut from the picture, and the stage's picture of that view lights the same LEDs (the store's `wave`
// hub, `../stage/ViewLights.tsx`); otherwise twelve drawn dots. Two layers: the trail the lit LEDs leave, fading as the
// eye forgets, and the strip, redrawn each frame.

import { type PointerEvent as ReactPointerEvent, useEffect, useId, useMemo, useRef, useState } from "react";

import { loadImage } from "../../../shared/lib/image";
import type { Face } from "../../../core/types";

import { cn } from "@ngfxe/ui-kit/utils";
import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { Dialog } from "@ngfxe/ui-kit/patterns/dialog";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Input, Label } from "@ngfxe/ui-kit/components/form";
import { useApp, useAppStore, useCore } from "../../../store/context";
import { usePhoneUi } from "../PhoneUi";
import { reducedMotion } from "@ngfxe/ui-kit/env";
import { boxOf, pointOf } from "@ngfxe/ui-kit/frame";
import {
  columnAt,
  columns,
  exposure,
  fitText,
  keySwing,
  LEDS,
  lit,
  MAX_CHARS,
  middle,
  motionSwing,
  SPAN,
  stripLevels,
  stripView,
} from "../../../model/status/wave";

/** The LEDs' colour where the face gives none: orange, about 590 nm (the Fun Shell's). */
const ORANGE: [number, number, number] = [255, 140, 0];
/** An unlit LED, and the air behind the strip. */
const DARK = "#3a2a1c";
const AIR = "#0b0b10";
/** How much of the light the air keeps per sixtieth of a second while the strip swings (the eye's persistence, a fading
 *  trail). */
const KEEP = 0.86;

/** Whether this browser offers device motion (`devicemotion`). */
function motionOffered(): boolean {
  return typeof window !== "undefined" && "DeviceMotionEvent" in window;
}

type Mode = "wave" | "still";

/** Where the strip is in the air: its place across the swing (0..1), speed, the key held, a drag, the device's sideways
 *  acceleration. */
interface Swing {
  x: number;
  v: number;
  way: -1 | 0 | 1;
  dragging: boolean;
  accel: number;
}

/** The strip as the air draws it: its picture (cut from the view's; null until loaded, or where there is none), the
 *  part of the picture it takes, and its LEDs' places in that part. */
interface Strip {
  img: HTMLImageElement | null;
  box: [number, number, number, number];
  leds: [number, number][];
}

/** Twelve drawn dots, where no view places the cover's LEDs. */
const DOTS: Strip = {
  img: null,
  box: [0, 0, 24, (LEDS + 1) * 20],
  leds: Array.from({ length: LEDS }, (_, k): [number, number] => [12, 20 * (k + 1)]),
};

/** `face`'s cover strip, its picture loaded through the core (`stripView`). */
function useStrip(face: Face | null): Strip {
  const core = useCore();
  const placed = useMemo(() => (face === null ? null : stripView(face)), [face]);
  const [img, setImg] = useState<HTMLImageElement | null>(null);
  useEffect(() => {
    if (placed === null) return;
    let live = true;
    core
      .skinUrl(placed.skin, placed.view)
      .then(async (u) => {
        const im = !live || u === null ? null : await loadImage(u);
        if (live && im !== null) setImg(im);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [core, placed]);
  return useMemo(() => {
    if (placed === null) return DOTS;
    const [x0, y0] = placed.box;
    return {
      img,
      box: placed.box,
      leds: placed.leds.map((l): [number, number] => {
        const [x, y] = middle(l.outline);
        return [x - x0, y - y0];
      }),
    };
  }, [placed, img]);
}

/** A lit LED's glow at `(x, y)`, radius `r`, in `rgb`. */
function glow(g: CanvasRenderingContext2D, x: number, y: number, r: number, rgb: string): void {
  const grad = g.createRadialGradient(x, y, 0, x, y, r);
  grad.addColorStop(0, "rgb(255 244 220)");
  grad.addColorStop(0.25, rgb);
  grad.addColorStop(1, "rgb(0 0 0 / 0)");
  g.fillStyle = grad;
  g.beginPath();
  g.arc(x, y, r, 0, 2 * Math.PI);
  g.fill();
}

/** The air: the trail and the strip swung across it, or the still. */
function Air({ text, mode, motion, face }: { text: string; mode: Mode; motion: boolean; face: Face | null }) {
  const store = useAppStore();
  const trail = useRef<HTMLCanvasElement | null>(null);
  const top = useRef<HTMLCanvasElement | null>(null);
  const state = useRef<Swing>({ x: 0.5, v: 0, way: 0, dragging: false, accel: 0 });
  const cols = useMemo(() => columns(text), [text]);
  const strip = useStrip(face);
  const rgb = face?.drawn_lights?.find((d) => d.kind === "cover")?.rgb ?? ORANGE;
  const colour = `rgb(${rgb[0]} ${rgb[1]} ${rgb[2]})`;

  // the still: every column at its place across the stroke's middle
  useEffect(() => {
    const c = trail.current;
    const g = c?.getContext("2d");
    if (!c || !g || mode !== "still") return;
    const { width: w, height: h } = c;
    top.current?.getContext("2d")?.clearRect(0, 0, w, h);
    g.fillStyle = AIR;
    g.fillRect(0, 0, w, h);
    const e = exposure(text);
    const pitch = h / (LEDS + 1);
    const span = w * SPAN;
    const step = e.width > 0 ? span / e.width : 0;
    for (const [col, led] of e.dots) {
      glow(g, w * (1 - SPAN) * 0.5 + (col + 0.5) * step, pitch * (led + 1), Math.min(step, pitch) * 0.6, colour);
    }
  }, [mode, text, colour]);

  // the swing: a frame per display refresh while the dialog is open in wave mode; the stage's strip told the column
  // shown, and dark again when it stops
  useEffect(() => {
    const c = trail.current;
    const g = c?.getContext("2d");
    const t = top.current?.getContext("2d");
    if (!c || !g || !t || mode !== "wave") return;
    g.fillStyle = AIR;
    g.fillRect(0, 0, c.width, c.height);
    const hub = store.getState().wave;
    let last = performance.now();
    let frame = 0;
    let shown = -1;
    const draw = (now: number) => {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const s = state.current;
      if (s.way !== 0 && !s.dragging) {
        const k = keySwing(s.x, s.way, dt);
        s.x = k.x;
        s.way = k.way;
      } else if (motion && !s.dragging) {
        const m = motionSwing(s.x, s.v, s.accel, dt);
        s.x = m.x;
        s.v = m.v;
      }
      const { width: w, height: h } = c;
      // the strip fitted to the air's height, its LEDs with it
      const [bx, by, bw, bh] = strip.box;
      const scale = (h * 0.92) / bh;
      const left = s.x * w - (bw * scale) / 2;
      const high = (h - bh * scale) / 2;
      const col = columnAt(cols.length, s.x);
      const mask = col === null ? 0 : (cols[col] ?? 0);
      if (mask !== shown && face !== null) {
        hub.publish(stripLevels(face, mask));
        shown = mask;
      }
      // the trail: what was lit fades by the time passed, whatever the display's rate, and the LEDs lit now are added
      g.fillStyle = `rgb(11 11 16 / ${(1 - Math.pow(KEEP, dt * 60)).toFixed(3)})`;
      g.fillRect(0, 0, w, h);
      const r = Math.max(3, (bh * scale) / (LEDS + 1) / 2.2);
      strip.leds.forEach(([lx, ly], k) => {
        if (lit(mask, k)) glow(g, left + lx * scale, high + ly * scale, r, colour);
      });
      // the strip itself over the trail, redrawn
      t.clearRect(0, 0, w, h);
      if (strip.img !== null) t.drawImage(strip.img, bx, by, bw, bh, left, high, bw * scale, bh * scale);
      strip.leds.forEach(([lx, ly], k) => {
        const x = left + lx * scale;
        const y = high + ly * scale;
        if (lit(mask, k)) {
          glow(t, x, y, r * 1.2, colour);
        } else if (strip.img === null) {
          t.fillStyle = DARK;
          t.beginPath();
          t.arc(x, y, r * 0.7, 0, 2 * Math.PI);
          t.fill();
        }
      });
      frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      t.clearRect(0, 0, c.width, c.height);
      if (face !== null) hub.publish(stripLevels(face, 0));
    };
  }, [mode, motion, cols, strip, colour, face, store]);

  // the device's sideways acceleration, while the person asked for it
  useEffect(() => {
    if (!motion || mode !== "wave") return;
    const on = (e: DeviceMotionEvent) => {
      state.current.accel = e.acceleration?.x ?? e.accelerationIncludingGravity?.x ?? 0;
    };
    window.addEventListener("devicemotion", on);
    return () => {
      window.removeEventListener("devicemotion", on);
    };
  }, [motion, mode]);

  const place = (e: ReactPointerEvent<HTMLDivElement>) => {
    const r = boxOf(e.currentTarget);
    state.current.x = Math.min(1, Math.max(0, (pointOf(e).x - r.left) / r.width));
  };
  return (
    <div
      role="img"
      tabIndex={0}
      aria-label={
        mode === "still" ? `“${text}” as a long exposure` : "Drag, or use the arrow keys, to swing the cover's lights"
      }
      className={cn(
        interactive({ focus: "outside", icon: "none", dim: false }),
        "relative w-full touch-none overflow-hidden rounded-md border",
      )}
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        state.current.dragging = true;
        place(e);
      }}
      onPointerMove={(e) => {
        if (state.current.dragging) place(e);
      }}
      onPointerUp={() => {
        state.current.dragging = false;
      }}
      onPointerCancel={() => {
        state.current.dragging = false;
      }}
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          e.preventDefault();
          state.current.way = e.key === "ArrowLeft" ? -1 : 1;
        }
      }}
      onKeyUp={(e) => {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") state.current.way = 0;
      }}
    >
      <canvas ref={trail} width={720} height={240} className="block h-auto w-full" aria-hidden="true" />
      <canvas ref={top} width={720} height={240} className="absolute inset-0 h-full w-full" aria-hidden="true" />
    </div>
  );
}

/** The dialog. */
export function WaveDialog() {
  const store = useAppStore();
  const ui2 = usePhoneUi();
  const open = useApp((s) => s.dialog === "wave");
  const face = useApp((s) => s.phone?.face ?? null);
  const close = () => {
    store.getState().closeDialog();
  };
  const id = useId();
  const [text, setText] = useState("HELLO");
  const [mode, setMode] = useState<Mode>(() => (reducedMotion() ? "still" : "wave"));
  const [motion, setMotion] = useState(false);
  const shown = fitText(text);
  const askMotion = async () => {
    // Safari asks the person first; the others offer the events as they are
    const ask = (DeviceMotionEvent as unknown as { requestPermission?: () => Promise<string> }).requestPermission;
    if (ask === undefined || (await ask()) === "granted") setMotion(true);
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      onCloseFocus={ui2.focusBack}
      beside
      title="Wave a message"
      description="Drawn by the emulator, not the cover's software."
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <Label htmlFor={`${id}-t`}>Message</Label>
          <Input
            id={`${id}-t`}
            value={text}
            maxLength={MAX_CHARS}
            className="max-w-56"
            onChange={(e) => {
              setText(e.target.value);
            }}
          />
          <Button
            variant="outline"
            aria-pressed={mode === "still"}
            onClick={() => {
              setMode(mode === "still" ? "wave" : "still");
            }}
          >
            {mode === "still" ? "Swing" : "Still"}
          </Button>
          {motionOffered() && mode === "wave" ? (
            <Button
              variant="outline"
              aria-pressed={motion}
              onClick={() => {
                if (motion) setMotion(false);
                else void askMotion();
              }}
            >
              Motion sensors
            </Button>
          ) : null}
        </div>
        <Air text={shown} mode={mode} motion={motion} face={face} />
        <span className="text-note text-muted-foreground tabular-nums">
          {mode === "still" ? `${shown.length} of ${MAX_CHARS} characters` : "Drag, or hold ← or →."}
        </span>
      </div>
    </Dialog>
  );
}
