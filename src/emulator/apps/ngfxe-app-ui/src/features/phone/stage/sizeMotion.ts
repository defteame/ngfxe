// SPDX-License-Identifier: MPL-2.0
// The phone's size in motion: the phone's box (`[data-phone-keys]`: scene, screen and stage lights as one element)
// eases from one size to the next, laid out only at a size's own scale, the screen crisp once still; its holder
// (`[data-scene-host]`) follows a pinch.
// - One way between sizes: the size control's steps (1× to the largest, plus Fit and Real), whatever takes them
//   (stepper, View sheet and menu, palette, keys, wheel, two fingers). `before` takes the box's place as shown
//   (mid-motion too), the store lays it out at the new scale, and `after` lays the box over that place and eases it
//   into its own (the kit's `flip`, `--dur-size` on `--ease-out`). It is laid so that the display is where it was shown
//   (`overDisplay`): what stands beside the phone in its box keeps its size, so the box as a whole does not grow as the
//   phone does. Where the stage scrolls, it is first scrolled so the phone's display stands in its middle (`after`'s
//   `recentre`): a size is about the display, not where the pointer is.
// - What does not grow as the display does is marked (`data-own-place`) and eases from its own old place and size with
//   it (`flipOwn`), or it would jump at the ease's first frame: the signs beside the case, which keep their size, a
//   drawn phone's case and keys, which have a least one (`MIN_WIDTH`), and the lid's button, which stands beside the box.
// - A pinch (`begin`, `follow`, `end`) never makes a free size: the fingers' distance ratio times `base` makes a scale,
//   and each time it passes the next threshold the pinch's step moves on by one (`pinchStep`, with a margin against a
//   hand's tremor). Fit is a step among the whole scales, and a scale so near it that they look alike is none
//   (`pinchSteps`). A pinch from a larger size ends at Fit at the least, so fingers drawn together always bring the phone
//   back there; a smaller size takes another from Fit. While the fingers are down the phone as it stands follows them
//   (`pinchShown`), a layer of its own that the browser moves and does not draw again. As they lift, that layer eases on
//   to where the step they reached has it (`#slide`), and there the phone is laid out, once and at rest: nothing is left
//   on its holder, and it needs no layer of its new size to ease. Laid out at every step on the way, a large photo was
//   drawn anew each time, and an iPhone ended the page for its memory; laid out first and eased then, it was drawn twice
//   at its new size. A layout the window makes meanwhile (turned, resized) ends the pinch where it is: the fingers begin
//   another from there.
// - Two fingers move what they are on as well (`PinchHold`: the whole phone's in `./phoneHold.ts`, a display's by itself
//   in `../closeup/useDisplayZoom.ts`): what lies between them stays there, its own edges no further than the glass's
//   (`keptIn`), and it is laid out with it in that place, or as near it as the stage or the frame scrolls.
//   Until their distance has changed by PINCH_SLOP they only move it.
// - A room changed by a person (the menu expanded or collapsed: `expect`): the same ease over the layout changes that
//   follow. A change the window alone makes (resized, turned) is immediate.
// - A stage whose display and keys are laid out each in its place (the drawn keys: `../closeup/CloseUp.tsx`) gives these
//   as its `parts`: as its room changes each eases from its own old place, so the display grows while the keys beside it
//   keep their size. A size chosen there is the display's alone. Where the keys themselves go elsewhere (`before`'s
//   `alone`), they are at their new places at once and the display alone eases, over them (`data-easing="display"`).
// - While the box eases it is marked (`data-easing`) and the stage's dither is hidden, so the ease's layer is the
//   phone's size rather than the dither's (with the lights lit, on the 3220 at an iPhone's Fit, a 136 MiB layer at DPR
//   3). The dither's mean is the stage's colour, so nothing looks lighter or darker meanwhile.
// - Under reduced motion none of it: each step at once, and the phone does not follow the fingers.

import { flip, motionEase, motionMs } from "@ngfxe/ui-kit/components/motion";
import { laidBoxOf } from "@ngfxe/ui-kit/frame";

/** How far past a step's half a pinch's scale must go to step (and back to step back), in scales. */
export const PINCH_MARGIN = 0.1;
/** By how much two fingers' distance changes before the size follows it, CSS pixels: less is a hand that moves both. */
export const PINCH_SLOP = 12;
/** How near Fit a whole scale is no step of its own, a share of Fit. */
const NEAR_FIT = 0.1;
/** The most the phone gives past the smallest and the largest size under two fingers, a share of its size. */
export const PINCH_GIVE = 0.04;
/** The longest the phone as the fingers left it waits for its step's layout, ms. */
const HOLD_MS = 250;
/** A display's frame, ms. */
const FRAME_MS = 17;

/** The sizes a pinch stops at, from the smallest on: the whole scales within `lo`..`hi` and `fit`, how many times its own
 *  pixels Fit shows the display at. A scale that looks like Fit is left out, unless it is the largest; so is 1 where Fit
 *  is below it, for it shows the same. `now`, the size shown, is always among them. */
export function pinchSteps(lo: number, hi: number, fit: number, now: number): number[] {
  const steps = new Set([now, fit]);
  for (let n = Math.ceil(lo); n <= hi; n++)
    if (n === hi || (Math.abs(n / fit - 1) >= NEAR_FIT && !(fit < 1 && n === 1))) steps.add(n);
  return [...steps].sort((a, b) => a - b);
}

/** The step a pinch's scale `s` stands at, from `step`: one step on past each threshold (half way to the next step,
 *  plus PINCH_MARGIN of the way), within `lo`..`hi` (`pinchSteps`). */
export function pinchStep(s: number, step: number, lo: number, hi: number, fit = step): number {
  const steps = pinchSteps(lo, hi, fit, step);
  let at = steps.indexOf(step);
  const past = (dir: 1 | -1) => {
    const [n, to] = [steps[at], steps[at + dir]];
    return n !== undefined && to !== undefined && (s - (n + (to - n) * (0.5 + PINCH_MARGIN))) * dir >= -1e-9;
  };
  while (past(1)) at++;
  while (past(-1)) at--;
  return steps[at] ?? step;
}

/** How large the phone shown at `base` is while a pinch's scale is `s` (a factor): as the fingers have it from `lo` to
 *  `hi`, a few percent past them, eased, never more than PINCH_GIVE. */
export function pinchShown(s: number, base: number, lo: number, hi: number): number {
  const held = Math.min(Math.max(s, lo), hi);
  return (held / base) * (1 + PINCH_GIVE * Math.tanh((s - held) / held));
}

/** A point of the page (client pixels), or of a box (its own pixels). */
export interface Point {
  x: number;
  y: number;
}

/** What two fingers hold of the phone, or of a display by itself, that moves with them. The points are the fingers'
 *  middle, in the page. */
export interface PinchHold {
  /** They took hold there: that place on the holder, its own pixels; null: nothing to hold. `fit`: it stands at Fit,
   *  which shows it so many times its own pixels. */
  takes(mid: Point, fit?: number): Point | null;
  /** They are there now, and it is shown `k` times as large as they took it (null: under reduced motion it is not shown
   *  so, only laid out): how far the place has gone with them, the holder's own pixels. `fit`: it goes to Fit, which
   *  shows it so many times its own pixels. */
  moved(mid: Point, k: number | null, fit?: number): Point;
  /** Lays it out so that the place is where they had it last. */
  lays(): void;
}

/** A box, or the glass it is seen through, along one side: where it begins and how long it is. */
export interface Side {
  at: number;
  long: number;
}

/** How far a box goes with two fingers along one side, `by` from where they took it, at `held`, and shown `k` times as
 *  large about there. Longer than the glass, it goes until its own edge is at the glass's; else it stands where it is
 *  laid out as well, about `middle` and whole. So it is where the layout to come has it, and nothing jumps. */
export function keptIn(box: Side, glass: Side, middle: number, held: number, k: number, by: number): number {
  const to = (k: number, by: number) => {
    const long = box.long * k;
    const end = glass.at + glass.long - long;
    const at = end < glass.at ? held + (box.at - held) * k + by : middle - long / 2;
    return Math.min(Math.max(at, Math.min(end, glass.at)), Math.max(end, glass.at));
  };
  // from exactly where it is laid out: a part of a pixel, if any
  return to(k, by) + box.at - to(1, 0) - (held + (box.at - held) * k);
}

/** The phone's display in its box: its centre and its size, the box's own pixels. */
export interface DisplayAt extends Point {
  w: number;
  h: number;
}

/** The box as shown, its display there (null: none known) and what has a place of its own, in the page. */
interface Shown {
  box: DOMRect;
  display: DisplayAt | null;
  own: Map<HTMLElement | SVGElement, DOMRect>;
}

/** What eases from its own old place (the file's head). */
const OWN = "[data-own-place]";
/** The steps in which such a part's way through its growing box is given: at most 0.2 px off between two. */
const WAY = 16;

/** How far apart two displays' proportions may be for them to be the same one. */
const SAME = 0.01;

/** Where the box laid out now (`last`) has to be shown for its display to be where `first` had it; the box's own place
 *  where the displays are not the same one (another lies on top, or it is turned). */
function overDisplay(first: Shown, last: Shown): DOMRect {
  const [a, b] = [first.display, last.display];
  if (a === null || b === null || Math.abs((a.w * b.h) / (a.h * b.w) - 1) > SAME) return first.box;
  const k = a.w / b.w;
  const { left, top, width, height } = last.box;
  return new DOMRect(a.x - (b.x - left) * k, a.y - (b.y - top) * k, width * k, height * k);
}

/** The box over where it was shown and eased into its own place, and with it what has one of its own. */
function flipBox(el: HTMLElement, first: Shown, last: Shown | null): (Animation | null)[] {
  if (last === null) return [];
  const from = overDisplay(first, last);
  const box = flip(el, from, { last: last.box });
  return [box, ...flipOwn(el, box && from, first, last)];
}

/** A part of the phone that moves by itself: its element, and the box of what is seen of it. */
export interface MovingPart {
  el: HTMLElement | SVGElement;
  box: () => DOMRect;
  /** It has the phone's display. */
  display?: boolean;
}

interface Pinch {
  d: number;
  base: number;
  step: number;
  lo: number;
  hi: number;
  fit: number;
  /** Their distance has changed the size: it follows them to the end. */
  sizes: boolean;
  /** Their middle as it was last. */
  mid: Point | null;
}

/** How far off its place a phone laid out after a pinch may be without an ease there, CSS pixels. */
const THERE = 1;

/** Whether what is laid out (`last`) stands where it was shown (`first`): the display, or the box where none is known. */
function there(first: Shown, last: Shown): boolean {
  const middle = ({ box, display }: Shown) =>
    display ?? { x: box.left + box.width / 2, y: box.top + box.height / 2, w: box.width, h: box.height };
  const [a, b] = [middle(first), middle(last)];
  const off = [a.x - b.x, a.y - b.y, (a.w - b.w) / 2, (a.h - b.h) / 2];
  return off.every((d) => Math.abs(d) <= THERE);
}

/** Each part that was there before eased from its own old place; every new place is read before the first one moves. */
function flipParts(parts: readonly MovingPart[], places: ReadonlyMap<Element, DOMRect>): (Animation | null)[] {
  return parts
    .map(({ el, box }) => ({ el, first: places.get(el), last: box(), own: laidBoxOf(el) }))
    .map(({ el, first, last, own }) =>
      first === undefined ? null : flip(el, first, { last, origin: [last.left - own.left, last.top - own.top] }),
    );
}

/** What has a place of its own eased from there in one line, at its own old size, whatever the box round it does: from
 *  `first` to `last`, the box itself eased from `from` (null: it stands still). What was not there before keeps its size
 *  and comes with the box. */
function flipOwn(el: HTMLElement, from: DOMRect | null, first: Shown, last: Shown): (Animation | null)[] {
  const ms = motionMs("--dur-size");
  if (ms <= 0) return [];
  const timing = { duration: ms, easing: motionEase("--ease-out") };
  const to = last.box;
  return [...last.own].map(([part, now]) => {
    if (typeof part.animate !== "function" || now.width <= 0 || now.height <= 0) return null;
    const box = from !== null && el.contains(part) ? from : to;
    const [k, dx, dy] = [box.width / to.width, box.left - to.left, box.top - to.top];
    const [x, y] = [now.left + now.width / 2, now.top + now.height / 2];
    const old = first.own.get(part);
    const was =
      old !== undefined && old.width > 0
        ? old
        : {
            left: box.left + (x - to.left) * k - now.width / 2,
            top: box.top + (y - to.top) * k - now.height / 2,
            width: now.width,
            height: now.height,
          };
    const [wx, wy] = [was.left + was.width / 2, was.top + was.height / 2];
    // `p` of the way: the box is moved by the rest of `dx`, `dy` and `s` of its size, about its corner; the part's middle
    // and size are that far along their own line
    const at = (p: number) => {
      const s = k + (1 - k) * p;
      const px = (v: number) => (Math.abs(v) < 0.005 ? "0px" : `${v.toFixed(2)}px`);
      const size = (a: number, b: number) => ((a + (b - a) * p) / (b * s)).toFixed(4);
      return {
        translate: `${px((wx + (x - wx) * p - to.left - dx * (1 - p)) / s - (x - to.left))} ${px(
          (wy + (y - wy) * p - to.top - dy * (1 - p)) / s - (y - to.top),
        )}`,
        scale: `${size(was.width, now.width)} ${size(was.height, now.height)}`,
      };
    };
    const off = [wx - box.left - (x - to.left) * k, wy - box.top - (y - to.top) * k];
    const grown = [was.width - now.width * k, was.height - now.height * k];
    if ([...off, ...grown].every((v) => Math.abs(v) < 0.5)) return null;
    const steps = k === 1 ? 1 : WAY;
    return part.animate(
      Array.from({ length: steps + 1 }, (_, i) => at(i / steps)),
      timing,
    );
  });
}

/** The phone box's motion, for the box given it (`attach`). */
export class SizeMotion {
  readonly #still: () => boolean;
  readonly #onStep: ((n: number | "fit") => void) | undefined;
  #el: HTMLElement | null = null;
  #host: HTMLElement | null = null;
  #display: () => DisplayAt | null = () => null;
  #parts: (() => MovingPart[]) | null = null;
  #hold: PinchHold | null = null;
  #pinch: Pinch | null = null;
  #first: Shown | null = null;
  /** The parts' places, taken with the box's. */
  #places = new Map<Element, DOMRect>();
  /** What is about to be laid out is a size, not a room. */
  #sized = false;
  /** Of its parts the display alone eases. */
  #alone = false;
  #anims: Animation[] = [];
  /** The layout just done had its display put in the stage's middle by `after`. */
  #centred = false;
  #until = 0;
  /** While a person's change is under way, the box's place as the last frame drew it (`expect`). */
  #drawn: Shown | null = null;
  #frame = 0;
  /** The fingers are up, and the phone eases to its place or its step's layout is to come: what ends that. */
  #waits: ReturnType<typeof setTimeout> | null = null;
  /** The pinch whose fingers are up, while the phone eases to its place. */
  #lifted: Pinch | null = null;
  /** Under reduced motion: a pinch's step is to be laid out, the fingers perhaps still down. */
  #steps = false;

  /** `still`: the person asked for less motion; `onStep`: a pinch step taken, Fit by its name (the store lays it out). */
  constructor(still: () => boolean, onStep?: (n: number | "fit") => void) {
    this.#still = still;
    this.#onStep = onStep;
  }

  /** The phone's box and its holder (null: none); `display`: where its display is in it; `hold`: what two fingers move
   *  (null: they only size it, about the display's middle). `parts`: what moves as the room changes, where that is not
   *  the box as a whole. */
  attach(
    el: HTMLElement | null,
    host: HTMLElement | null = null,
    display: () => DisplayAt | null = () => null,
    parts: (() => MovingPart[]) | null = null,
    hold: PinchHold | null = null,
  ): void {
    this.#el = el;
    this.#host = host;
    this.#display = display;
    this.#parts = parts;
    this.#hold = hold;
  }

  /** The box, its display and what has a place of its own, as shown now. */
  #shown(): Shown | null {
    const el = this.#el;
    if (!el) return null;
    const box = laidBoxOf(el);
    const at = this.#display();
    const k = el.offsetWidth > 0 ? box.width / el.offsetWidth : 1;
    const display = at && { x: box.left + at.x * k, y: box.top + at.y * k, w: at.w * k, h: at.h * k };
    const own = (this.#host ?? el).querySelectorAll<HTMLElement | SVGElement>(OWN);
    return { box, display, own: new Map([...own].map((part) => [part, laidBoxOf(part)])) };
  }

  get pinching(): boolean {
    return this.#pinch !== null;
  }

  /** A person changed the phone's room (the menu shown or hidden): layout changes in the next `ms` ease from where the
   *  phone stood. */
  expect(ms = 500): void {
    this.#until = performance.now() + ms;
    this.#follow();
  }

  /** The box's place at each frame while a change is expected: a layout the window forces meanwhile (a resize,
   *  browser's full screen) moves the box before the stage is told, so `before` takes its place as last drawn. A place
   *  taken for a layout that never came goes with the last of them: the next ease would begin there.
   */
  #follow(): void {
    if (this.#frame !== 0 || typeof requestAnimationFrame !== "function") return;
    const frame = () => {
      this.#drawn = this.#shown();
      this.#frame = this.expecting ? requestAnimationFrame(frame) : 0;
      if (this.#frame !== 0) return;
      this.#drawn = null;
      this.#first = null;
    };
    this.#frame = requestAnimationFrame(frame);
  }

  /** Whether a room change by a person is under way (`expect`). */
  get expecting(): boolean {
    return performance.now() < this.#until;
  }

  /** A size (`sized`) or room change is about to be laid out: the box's place now, as shown. Of both it is the room's.
   *  `alone`: of the box's parts the display alone eases. */
  before(sized = false, alone = false): void {
    if (!this.#el) return;
    if (this.#first === null) {
      this.#sized = sized;
      this.#alone = alone;
    } else {
      this.#sized &&= sized;
      this.#alone ||= alone;
    }
    if (this.#first !== null) return;
    this.#first = this.#drawn ?? this.#shown();
    this.#places = new Map(this.#parts?.().map((p) => [p.el, p.box()]));
  }

  /** The new layout is in: the box laid over its old place and eased into its own (not under reduced motion), after
   *  `recentre` (the stage scrolled so the display is in its middle; where the layout is a pinch's step, so that it is
   *  where the fingers had it). A layout without `before` leaves the motion as it is, but for a pinch: the phone the
   *  fingers moved is no longer the one laid out. One that comes before the phone is at the place the fingers sent it to
   *  has their step laid out next. */
  after(recentre?: () => void): void {
    const lifted = this.#lifted;
    this.#lifted = null;
    this.#laid(recentre);
    if (lifted !== null && lifted.step !== lifted.base) this.#tell(lifted);
  }

  #laid(recentre?: () => void): void {
    const el = this.#el;
    const first = this.#first;
    const pinched = this.#waits !== null || this.#steps;
    this.#steps = false;
    // the layout of a pinch's step, or one that comes under the fingers: the holder as it was, before the box's new place
    // is read (under reduced motion a pinch's steps are laid out as it goes)
    if (this.#waits !== null || (this.#pinch !== null && !this.#still())) {
      this.#pinch = null;
      this.#release();
    }
    this.#centred = first !== null && recentre !== undefined;
    if (first === null) return;
    this.#first = null;
    for (const a of this.#anims.splice(0)) a.cancel();
    if (recentre !== undefined && pinched && this.#hold !== null) this.#hold.lays();
    else recentre?.();
    if (!el || this.#still()) return;
    const last = this.#shown();
    let eased: (Animation | null)[];
    // at its place already: what keeps a size of its own comes to its own
    if (pinched && last !== null && there(first, last)) eased = flipOwn(el, null, first, last);
    else if (this.#parts === null || this.#sized) eased = flipBox(el, first, last);
    else {
      const parts = this.#parts().filter((p) => !this.#alone || p.display === true);
      eased = flipParts(parts, this.#places);
    }
    this.#anims = eased.filter((a) => a !== null);
    this.#marked(el, this.#anims[0] ?? null, this.#parts !== null && !this.#sized && this.#alone ? "display" : "");
  }

  /** `recentre` for a layout that no person's change brought (the device turned), told after `after`: at once, with what
   *  still eases ended first, for the display is read where it is drawn. Nothing where `after` has done it: the ease that
   *  it began shows the display elsewhere. */
  centre(recentre: () => void): void {
    if (this.#centred) return;
    for (const a of this.#anims.splice(0)) a.cancel();
    if (this.#el) this.#marked(this.#el, null);
    recentre();
  }

  /** The box marked while `anim` eases it (`data-easing`). The stage's dither is hidden meanwhile (`globals.css`): its
   *  box reaches far past the phone's, and the ease's layer is as large as all it paints. */
  #marked(el: HTMLElement, anim: Animation | null, what = ""): void {
    if (!anim) {
      el.removeAttribute("data-easing");
      return;
    }
    el.setAttribute("data-easing", what);
    const done = () => {
      if (this.#anims[0] === anim) el.removeAttribute("data-easing");
    };
    anim.addEventListener("finish", done);
    anim.addEventListener("cancel", done);
  }

  /** A pinch begins: the fingers' distance, the times shown, the smallest and largest scale, the fingers' middle, and the
   *  times Fit shows. */
  begin(d: number, from: number, lo: number, hi: number, mid: Point | null = null, fit = from): void {
    if (d <= 0) return;
    const lifted = this.#lifted;
    if (lifted !== null) {
      // before it was at its place: laid out there now, and where that is another size these fingers begin from it
      this.#land(lifted);
      if (lifted.step !== lifted.base) return;
    }
    if (this.#waits !== null) this.#release();
    this.#steps = false;
    // from above Fit no further than Fit; a fit below the least scale is the smallest size
    const least = from > fit ? fit : Math.min(lo, from, fit);
    // no place taken before is where the fingers find it
    this.#first = null;
    this.#pinch = { d, base: from, step: from, lo: least, hi: Math.max(hi, from), fit, sizes: false, mid };
    const host = this.#host;
    if (this.#hold !== null) for (const a of this.#anims.splice(0)) a.cancel();
    const at =
      this.#hold === null || mid === null ? this.#display() : this.#hold.takes(mid, from === fit ? fit : undefined);
    if (!host || !at || this.#still()) return;
    for (const a of this.#anims.splice(0)) a.cancel();
    host.style.transition = "none";
    host.style.transformOrigin = `${String(at.x)}px ${String(at.y)}px`;
    // a layer of its own from here to the lift, without the stage's dither (`#marked`)
    host.style.willChange = "transform";
    this.#el?.setAttribute("data-easing", "");
  }

  /** The fingers moved: a step where their scale passed a threshold, the phone after them. */
  follow(d: number, mid: Point | null = null): void {
    const p = this.#pinch;
    if (!p || d <= 0) return;
    p.mid = mid;
    if (!p.sizes && Math.abs(d - p.d) >= PINCH_SLOP) {
      p.sizes = true;
      // from here on, so that nothing jumps
      p.d += Math.sign(d - p.d) * PINCH_SLOP;
    }
    const s = p.sizes ? (p.base * d) / p.d : p.base;
    const next = pinchStep(s, p.step, p.lo, p.hi, p.fit);
    const stepped = next !== p.step;
    p.step = next;
    // under reduced motion it is laid out at each step and does not follow between them
    const k = this.#still() ? null : pinchShown(s, p.base, p.lo, p.hi);
    const by = this.#hold === null || mid === null ? null : this.#hold.moved(mid, k);
    if (k !== null) this.#show(k, by);
    else if (stepped) {
      this.#steps = true;
      this.#tell(p);
    } else this.#hold?.lays();
  }

  /** The step a pinch reached, Fit by its name. */
  #tell(p: Pinch): void {
    this.#onStep?.(p.step === p.fit ? "fit" : p.step);
  }

  /** The fingers lifted: the pinch's step (null: no pinch). The phone eases on to where that step has it, and is laid
   *  out there (`#land`). */
  end(): number | null {
    const p = this.#pinch;
    this.#pinch = null;
    if (!p) return null;
    if (this.#still()) return p.step;
    const k = p.step / p.base;
    this.#lifted = p;
    const fit = p.step === p.fit ? p.fit : undefined;
    this.#slide(k, p.mid === null ? undefined : this.#hold?.moved(p.mid, k, fit), () => {
      this.#land(p);
    });
    return p.step;
  }

  /** The phone is where the fingers sent it: laid out there, at their step. */
  #land(p: Pinch): void {
    this.#lifted = null;
    // from where it is now, whatever was told while the fingers were down
    this.#first = null;
    if (this.#waits !== null) clearTimeout(this.#waits);
    this.#waits = null;
    if (p.step !== p.base) {
      this.#waits = setTimeout(() => {
        // never laid out: back to the size it has
        this.#slide(1, { x: 0, y: 0 }, () => {
          this.#release();
        });
      }, HOLD_MS);
      this.#tell(p);
      return;
    }
    const hold = this.#hold;
    this.#steps = true;
    if (hold !== null) this.before(true);
    this.#release();
    // no larger or smaller, but moved perhaps
    this.#laid(() => {
      hold?.lays();
    });
  }

  /** The holder eased to `k` times its size and `by` from its place (none: as it is), then `done`; at once where it is
   *  there already. */
  #slide(k: number, by: Point | undefined, done: () => void): void {
    const host = this.#host;
    const ms = motionMs("--dur-size");
    const [x = 0, y = 0] = (host?.style.translate ?? "").split(" ").map((v) => Number.parseFloat(v) || 0);
    const to = by ?? { x, y };
    const now = Number.parseFloat(host?.style.scale ?? "") || 1;
    const near = Math.abs(now - k) < 0.001 && Math.hypot(to.x - x, to.y - y) < 0.5;
    if (host === null || ms <= 0 || near) {
      this.#waits = null;
      done();
      return;
    }
    host.style.transition = "scale var(--dur-size) var(--ease-out), translate var(--dur-size) var(--ease-out)";
    this.#show(k, by === undefined ? null : to);
    // the ease's first frame is the next one
    this.#waits = setTimeout(done, ms + FRAME_MS);
  }

  /** Nothing of a pinch left on the holder: no layer of its own, the screen crisp. */
  #release(): void {
    if (this.#waits !== null) clearTimeout(this.#waits);
    this.#waits = null;
    const host = this.#host;
    if (host)
      for (const k of ["scale", "translate", "transition", "transform-origin", "will-change"])
        host.style.removeProperty(k);
    this.#el?.removeAttribute("data-easing");
  }

  #show(k: number, by: Point | null): void {
    const host = this.#host;
    if (!host) return;
    host.style.scale = Math.abs(k - 1) < 0.0005 ? "" : String(k);
    if (by !== null) host.style.translate = `${String(by.x)}px ${String(by.y)}px`;
  }
}
