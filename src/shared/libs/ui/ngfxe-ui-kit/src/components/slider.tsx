// SPDX-License-Identifier: MPL-2.0
// A slider: the platform's range input, drawn the same under every pointer (a 6 px track filled in the accent, the
// accent's thumb; its keys and forced-colours look the platform's), and `ValueSlider`, with its value in words beside
// its name (`PercentSlider`: a percentage). React does not render the value slider as it moves: its value is the
// input's own; a move goes to `onLive` (and is written straight into the element beside it), a settled value (pointer
// released, a key) to `onCommit`, and a new `value` from outside (a Reset) is set on the input. Its box is a switch's
// height; under a finger it is 44 px high.
//
// A finger on a slider (`../tap.ts`'s rule): the browser's range input takes a touch at once, jumping to the finger
// even when it sets off to scroll the list. Where a finger is the device's pointer (`pointer: coarse`) the input lets
// pointers through to its ground (`useSliderGround`), which moves the value only once the finger moves along the slider
// past the slop, or on a tap; a finger moving across it scrolls the list and changes nothing. A mouse there behaves as
// on the input; the keyboard is always the input's, as is everything where a mouse is the device's pointer.

import { useEffect, useRef, type ComponentProps, type PointerEvent, type Ref } from "react";

import { boxOf, pointOf } from "../frame";
import { byFinger, SLOP_PX } from "../tap";
import { tokenPx } from "../tokens";
import { cn } from "../utils";

/** The input's own value setter: a value set through it is one React's `onChange` sees (as a person's). */
const VALUE =
  typeof HTMLInputElement === "undefined"
    ? undefined
    : Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");

/** The value at a point of the slider (the page's pixels), on its step: the thumb's travel is the track less a thumb. */
function valueAt(el: HTMLInputElement, x: number): string {
  const r = boxOf(el);
  const min = Number(el.min === "" ? 0 : el.min);
  const max = Number(el.max === "" ? 100 : el.max);
  const step = el.step === "" ? 1 : el.step === "any" ? 0 : Number(el.step);
  // a finger's thumb (the switch's), else the platform's (16 px)
  const own = tokenPx("--spacing-thumb");
  const thumb = Math.min(Number.isFinite(own) && own > 0 ? own : 16, r.width / 4);
  const at = Math.min(1, Math.max(0, (x - r.left - thumb / 2) / Math.max(1, r.width - thumb)));
  const raw = min + at * (max - min);
  if (!(step > 0)) return String(raw);
  const places = (String(step).split(".")[1] ?? "").length;
  return String(Number((min + Math.round((raw - min) / step) * step).toFixed(places)));
}

/** The share of the track the value fills, written on the input (`--slider-fill`) for a finger's track to draw. */
function paintFill(el: HTMLInputElement): void {
  const min = Number(el.min === "" ? 0 : el.min);
  const max = Number(el.max === "" ? 100 : el.max);
  const at = max > min ? (Number(el.value) - min) / (max - min) : 0;
  el.style.setProperty("--slider-fill", `${String(Math.round(Math.min(1, Math.max(0, at)) * 1e4) / 100)}%`);
}

/** The value put on the input as a person's move: `input` told (and `change` where `settled`). True: it moved. */
function put(el: HTMLInputElement, v: string): boolean {
  if (el.value === v || Number(el.value) === Number(v)) return false;
  VALUE?.set?.call(el, v);
  el.dispatchEvent(new Event("input", { bubbles: true }));
  return true;
}

/** The pointers on a slider's ground: one at a time — a finger by the rule, the mouse at once. */
function useSliderGround(input: { current: HTMLInputElement | null }) {
  const at = useRef<{ id: number; x: number; y: number; finger: boolean; sliding: boolean; moved: boolean } | null>(
    null,
  );
  const live = (el: HTMLInputElement | null): el is HTMLInputElement =>
    el !== null && !el.disabled && getComputedStyle(el).pointerEvents === "none";
  const end = (settled: boolean) => {
    const el = input.current;
    const g = at.current;
    at.current = null;
    if (el && g?.moved && settled) el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  return {
    onPointerDown(e: PointerEvent<HTMLSpanElement>) {
      const el = input.current;
      if (!live(el) || e.button !== 0 || at.current) return;
      const finger = byFinger(e);
      const { x, y } = pointOf(e);
      at.current = { id: e.pointerId, x, y, finger, sliding: !finger, moved: false };
      if (finger) return;
      // the mouse: as the input's own press — the value under it, the keyboard on the slider, dragged until it lifts
      e.preventDefault();
      el.focus();
      e.currentTarget.setPointerCapture(e.pointerId);
      at.current.moved = put(el, valueAt(el, x));
    },
    onPointerMove(e: PointerEvent<HTMLSpanElement>) {
      const el = input.current;
      const g = at.current;
      if (!el || g?.id !== e.pointerId) return;
      const { x, y } = pointOf(e);
      if (!g.sliding) {
        const dx = Math.abs(x - g.x);
        const dy = Math.abs(y - g.y);
        // along the slider past the slop: the finger slides it; across it, the browser scrolls (and cancels)
        if (dx <= SLOP_PX || dx < dy) return;
        g.sliding = true;
        e.currentTarget.setPointerCapture(e.pointerId);
      }
      if (put(el, valueAt(el, x))) g.moved = true;
    },
    onPointerUp(e: PointerEvent<HTMLSpanElement>) {
      const el = input.current;
      const g = at.current;
      if (!el || g?.id !== e.pointerId) return;
      // a finger's tap: the value at the tap, as the input's own tap gives it
      const { x, y } = pointOf(e);
      if (g.finger && !g.sliding && Math.hypot(x - g.x, y - g.y) <= SLOP_PX) {
        if (put(el, valueAt(el, x))) g.moved = true;
      }
      end(true);
    },
    onPointerCancel(e: PointerEvent<HTMLSpanElement>) {
      if (at.current?.id === e.pointerId) end(at.current.sliding);
    },
  };
}

/** A ref to the input both here and the caller's. */
function both(own: { current: HTMLInputElement | null }, theirs: Ref<HTMLInputElement> | undefined) {
  return (el: HTMLInputElement | null) => {
    own.current = el;
    if (typeof theirs === "function") theirs(el);
    else if (theirs) theirs.current = el;
  };
}

/** The drawn slider, under every pointer: its track filled to the value (the hue, then the field's level), its thumb
 *  the hue's with the card's ring. */
const DRAWN = [
  "appearance-none bg-transparent",
  "[&::-webkit-slider-runnable-track]:h-1.5 [&::-webkit-slider-runnable-track]:rounded-full [&::-webkit-slider-runnable-track]:bg-[linear-gradient(to_right,var(--primary)_var(--slider-fill,50%),var(--input)_var(--slider-fill,50%))]",
  // under the pointer and held, the thumb's fill the primary action's steps (1.12 to 1.18:1, 1.16 to 1.3:1)
  "not-disabled:hover:[&::-webkit-slider-thumb]:bg-primary-hover not-disabled:pressed:[&::-webkit-slider-thumb]:bg-primary-pressed not-disabled:hover:[&::-moz-range-thumb]:bg-primary-hover not-disabled:pressed:[&::-moz-range-thumb]:bg-primary-pressed demo-hover:[&::-webkit-slider-thumb]:bg-primary-hover demo-hover:[&::-moz-range-thumb]:bg-primary-hover",
  "[&::-webkit-slider-thumb]:-mt-[calc((var(--spacing-thumb)-0.375rem)/2)] [&::-webkit-slider-thumb]:size-(--spacing-thumb) [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:border-2 [&::-webkit-slider-thumb]:border-card [&::-webkit-slider-thumb]:bg-primary",
  "[&::-moz-range-track]:h-1.5 [&::-moz-range-track]:rounded-full [&::-moz-range-track]:bg-input [&::-moz-range-progress]:h-1.5 [&::-moz-range-progress]:rounded-full [&::-moz-range-progress]:bg-primary",
  "[&::-moz-range-thumb]:size-(--spacing-thumb) [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-2 [&::-moz-range-thumb]:border-card [&::-moz-range-thumb]:bg-primary",
].join(" ");

/** The keyboard's ring round the thumb, apart from its fill in the ring's hue as round a primary button's, its rim
 *  the ground between (the apart gap less the rim's width, `--focus-offset-inset`); under forced colours the
 *  platform's outline on the thumb too. */
const THUMB_RING = [
  "focus-visible:[&::-webkit-slider-thumb]:outline-(length:--focus-width) focus-visible:[&::-webkit-slider-thumb]:outline-offset-[calc(var(--focus-offset-apart)+var(--focus-offset-inset))] focus-visible:[&::-webkit-slider-thumb]:outline-ring focus-visible:[&::-webkit-slider-thumb]:outline-solid",
  "focus-visible:[&::-moz-range-thumb]:outline-(length:--focus-width) focus-visible:[&::-moz-range-thumb]:outline-offset-[calc(var(--focus-offset-apart)+var(--focus-offset-inset))] focus-visible:[&::-moz-range-thumb]:outline-ring focus-visible:[&::-moz-range-thumb]:outline-solid",
  "demo-focus:[&::-webkit-slider-thumb]:outline-(length:--focus-width) demo-focus:[&::-webkit-slider-thumb]:outline-offset-[calc(var(--focus-offset-apart)+var(--focus-offset-inset))] demo-focus:[&::-webkit-slider-thumb]:outline-ring demo-focus:[&::-webkit-slider-thumb]:outline-solid",
].join(" ");

function Slider({ className, ref, ...props }: ComponentProps<"input">) {
  const input = useRef<HTMLInputElement | null>(null);
  const ground = useSliderGround(input);
  // the fill follows the value: as it moves, and as one comes from outside (each render)
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    const paint = () => {
      paintFill(el);
    };
    paint();
    el.addEventListener("input", paint);
    return () => {
      el.removeEventListener("input", paint);
    };
  });
  return (
    // the ground: a phone's or a tablet's pointers come to it (the input lets them through), and a finger across it
    // scrolls
    <span
      className="relative block w-full min-w-0 [touch-action:var(--pan-down)_pinch-zoom]"
      data-slot="slider-ground"
      {...ground}
    >
      <input
        ref={both(input, ref)}
        type="range"
        data-slot="slider"
        className={cn(
          // the ring round the thumb a person moves, its rim the ground between, not round the whole row
          "outline-none",
          THUMB_RING,
          "block h-(--spacing-switch-h) w-full min-w-0 rounded-full accent-primary disabled:opacity-(--opacity-disabled) pointer-coarse:pointer-events-none pointer-coarse:h-11",
          DRAWN,
          className,
        )}
        {...props}
      />
    </span>
  );
}

/** A share as people read it: `120 %`. */
function percentWords(share: number): string {
  return `${Math.round(share * 100)} %`;
}

/** A value slider's props (`ValueSlider`). */
interface ValueSliderProps {
  id: string;
  label: string;
  /** The value kept. */
  value: number;
  min: number;
  max: number;
  step: number;
  /** A value marked on the slider's scale (its default). */
  mark: number;
  /** The input's own value is the value times this, a whole number (a share's hundredths: 100; whole units: 1). */
  scale?: number;
  /** The value as written beside the slider. */
  words: (value: number) => string;
  /** The value for a screen reader (`aria-valuetext`), where it differs from `words` (a sign it would not read, a
   *  unit it would spell out). */
  spoken?: ((value: number) => string) | undefined;
  disabled?: boolean;
  title?: string | undefined;
  /** The slider moved (not yet kept). */
  onLive?: ((value: number) => void) | undefined;
  /** A value settled: kept. */
  onCommit: (value: number) => void;
}

/** A value between `min` and `max` on a slider, with its name and its words. */
function ValueSlider({
  id,
  label,
  value,
  min,
  max,
  step,
  mark,
  scale = 1,
  words,
  spoken,
  disabled = false,
  title,
  onLive,
  onCommit,
}: ValueSliderProps) {
  const input = useRef<HTMLInputElement>(null);
  const out = useRef<HTMLOutputElement>(null);
  const live = useRef(onLive);
  const commit = useRef(onCommit);
  const said = useRef({ words, spoken: spoken ?? words });
  useEffect(() => {
    live.current = onLive;
    commit.current = onCommit;
    said.current = { words, spoken: spoken ?? words };
  });
  // the platform's own events, not React's (whose `change` is the platform's `input`): `input` as it moves, `change`
  // once a value is settled
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    const valueNow = () => Number(el.value) / scale;
    const moved = () => {
      const v = valueNow();
      if (out.current) out.current.textContent = said.current.words(v);
      el.setAttribute("aria-valuetext", said.current.spoken(v));
      live.current?.(v);
    };
    const settled = () => {
      commit.current(valueNow());
    };
    el.addEventListener("input", moved);
    el.addEventListener("change", settled);
    return () => {
      el.removeEventListener("input", moved);
      el.removeEventListener("change", settled);
    };
  }, [scale]);
  // a value from outside (kept elsewhere, a Reset): on the input, and beside it
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    const v = String(Math.round(value * scale));
    if (el.value !== v) el.value = v;
    paintFill(el);
    el.setAttribute("aria-valuetext", said.current.spoken(value));
    if (out.current) out.current.textContent = said.current.words(value);
  }, [value, scale]);
  const marks = `${id}-marks`;
  return (
    <div className="flex flex-col gap-1" data-slider={id}>
      <div className="flex items-baseline justify-between gap-3">
        <label htmlFor={id} className="text-body text-muted-foreground">
          {label}
        </label>
        <output ref={out} htmlFor={id} className="text-note text-foreground tabular-nums">
          {words(value)}
        </output>
      </div>
      <Slider
        ref={input}
        id={id}
        min={Math.round(min * scale)}
        max={Math.round(max * scale)}
        step={Math.round(step * scale)}
        defaultValue={Math.round(value * scale)}
        list={marks}
        disabled={disabled}
        title={title}
      />
      <datalist id={marks}>
        <option value={Math.round(mark * scale)} />
      </datalist>
    </div>
  );
}

/** A share between `min` and `max` (1 is 100 %) on a slider, with its name and its percentage. */
function PercentSlider({
  min = 0,
  max = 2,
  step = 0.05,
  mark = 1,
  ...props
}: Omit<ValueSliderProps, "min" | "max" | "step" | "mark" | "scale" | "words" | "spoken"> & {
  min?: number;
  max?: number;
  step?: number;
  /** A share marked on the slider's scale (its default). */
  mark?: number;
}) {
  return <ValueSlider {...props} min={min} max={max} step={step} mark={mark} scale={100} words={percentWords} />;
}

export { PercentSlider, Slider, ValueSlider };
