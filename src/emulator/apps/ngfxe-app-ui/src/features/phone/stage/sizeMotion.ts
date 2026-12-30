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
//   hand's tremor). While the fingers are down the phone as it stands follows them (`pinchShown`, about the display's
//   centre), a layer of its own that the browser moves and does not draw again; as they lift it is laid out once, at the
//   step they reached, and eased into it from where it was seen. Laid out at every step on the way, a large photo was
//   drawn anew each time, and an iPhone ended the page for its memory. Nothing of it is left on its holder. A layout
//   the window makes meanwhile (turned, resized) ends the pinch where it is: the fingers begin another from there. From
//   a fit between two scales the first step each way is the scale beside it.
// - Where the display alone changes its size (`PinchHold`: `../closeup/useDisplayZoom.ts`) the two fingers move it as
//   well: what lies between them stays there, and as they lift, the display is laid out with it in that place, or as near
//   it as its frame allows.
// - A room changed by a person (the menu expanded or collapsed: `expect`): the same ease over the layout changes that
//   follow. A change the window alone makes (resized, turned) is immediate.
// - A stage whose display and keys are laid out each in its place (the drawn keys: `../closeup/CloseUp.tsx`) gives these
//   as its `parts`: as its room changes each eases from its own old place, so the display grows while the keys beside it
//   keep their size. A size chosen there is the display's alone.
// - While the box eases it is marked (`data-easing`) and the stage's dither is hidden, so the ease's layer is the
//   phone's size rather than the dither's (with the lights lit, on the 3220 at an iPhone's Fit, a 136 MiB layer at DPR
//   3). The dither's mean is the stage's colour, so nothing looks lighter or darker meanwhile.
// - Under reduced motion none of it: each step at once, and the phone does not follow the fingers.

import { flip, motionEase, motionMs } from "@ngfxe/ui-kit/components/motion";
import { laidBoxOf } from "@ngfxe/ui-kit/frame";

/** How far past a step's half a pinch's scale must go to step (and back to step back), in scales. */
export const PINCH_MARGIN = 0.1;
/** The most the phone gives past the smallest and the largest size under two fingers, a share of its size. */
export const PINCH_GIVE = 0.04;
/** The longest the phone as the fingers left it waits for its step's layout, ms. */
const HOLD_MS = 250;

/** The step a pinch's scale `s` stands at, from `step`: one step on past each threshold (half way to the next step,
 *  plus PINCH_MARGIN of the way), within `lo`..`hi`. The steps are the whole scales and `own`, the size it began at
 *  (from below 1 on: 1 shows what is shown). */
export function pinchStep(s: number, step: number, lo: number, hi: number, own = step): number {
  const next = (n: number, dir: 1 | -1) => {
    const whole = dir > 0 ? Math.max(2, Math.floor(n) + 1) : Math.ceil(n) - 1;
    return (own - n) * dir > 0 && (whole - own) * dir > 0 ? own : whole;
  };
  const past = (n: number, dir: 1 | -1) => {
    const to = next(n, dir);
    if (dir > 0 ? to > hi : to < lo) return false;
    return (s - (n + (to - n) * (0.5 + PINCH_MARGIN))) * dir >= -1e-9;
  };
  let n = step;
  while (past(n, 1)) n = next(n, 1);
  while (past(n, -1)) n = next(n, -1);
  return n;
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

/** What two fingers hold of a display that moves with them. The points are the fingers' middle, in the page. */
export interface PinchHold {
  /** They took hold there: that place on the holder, its own pixels; null: nothing to hold. */
  takes(mid: Point): Point | null;
  /** They are there now: how far the place has gone with them, the holder's own pixels. */
  moved(mid: Point): Point;
  /** Lays the display out so that the place is where they had it last. */
  lays(): void;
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
}

interface Pinch {
  d: number;
  base: number;
  step: number;
  lo: number;
  hi: number;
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
  readonly #onStep: ((n: number) => void) | undefined;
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
  #anims: Animation[] = [];
  /** The layout just done had its display put in the stage's middle by `after`. */
  #centred = false;
  #until = 0;
  /** While a person's change is under way, the box's place as the last frame drew it (`expect`). */
  #drawn: Shown | null = null;
  #frame = 0;
  /** The fingers are up and their step's layout is to come: what gives it up. */
  #waits: ReturnType<typeof setTimeout> | null = null;

  /** `still`: the person asked for less motion; `onStep`: a pinch step taken (the store lays it out). */
  constructor(still: () => boolean, onStep?: (n: number) => void) {
    this.#still = still;
    this.#onStep = onStep;
  }

  /** The phone's box and its holder (null: none); `display`: where its display is in it, about whose middle a pinch goes;
   *  or `hold`: it goes with the fingers. `parts`: what moves as the room changes, where that is not the box as a whole. */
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
   *  browser's full screen) moves the box before the stage is told, so `before` takes its place as last drawn.
   */
  #follow(): void {
    if (this.#frame !== 0 || typeof requestAnimationFrame !== "function") return;
    const frame = () => {
      this.#drawn = this.#shown();
      this.#frame = this.expecting ? requestAnimationFrame(frame) : 0;
      if (this.#frame === 0) this.#drawn = null;
    };
    this.#frame = requestAnimationFrame(frame);
  }

  /** Whether a room change by a person is under way (`expect`). */
  get expecting(): boolean {
    return performance.now() < this.#until;
  }

  /** A size (`sized`) or room change is about to be laid out: the box's place now, as shown. Of both it is the room's. */
  before(sized = false): void {
    if (!this.#el) return;
    if (this.#first === null) this.#sized = sized;
    else this.#sized &&= sized;
    if (this.#first !== null) return;
    this.#first = this.#drawn ?? this.#shown();
    this.#places = new Map(this.#parts?.().map((p) => [p.el, p.box()]));
  }

  /** The new layout is in: the box laid over its old place and eased into its own (not under reduced motion), after
   *  `recentre` (the stage scrolled so the display is in its middle). A layout without `before` leaves the motion as it
   *  is, but for a pinch: the phone the fingers moved is no longer the one laid out. */
  after(recentre?: () => void): void {
    const el = this.#el;
    const first = this.#first;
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
    recentre?.();
    if (!el || this.#still()) return;
    const last = this.#shown();
    const eased =
      this.#parts === null || this.#sized ? flipBox(el, first, last) : flipParts(this.#parts(), this.#places);
    this.#anims = eased.filter((a) => a !== null);
    this.#marked(el, this.#anims[0] ?? null);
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
  #marked(el: HTMLElement, anim: Animation | null): void {
    if (!anim) {
      el.removeAttribute("data-easing");
      return;
    }
    el.setAttribute("data-easing", "");
    const done = () => {
      if (this.#anims[0] === anim) el.removeAttribute("data-easing");
    };
    anim.addEventListener("finish", done);
    anim.addEventListener("cancel", done);
  }

  /** A pinch begins: the fingers' distance, the times shown, the smallest and largest scale, and the fingers' middle. */
  begin(d: number, from: number, lo: number, hi: number, mid: Point | null = null): void {
    if (d <= 0) return;
    if (this.#waits !== null) this.#release();
    this.#pinch = { d, base: from, step: from, lo: Math.min(lo, from), hi: Math.max(hi, from) };
    const host = this.#host;
    if (this.#hold !== null) for (const a of this.#anims.splice(0)) a.cancel();
    const at = this.#hold === null || mid === null ? this.#display() : this.#hold.takes(mid);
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
    const s = (p.base * d) / p.d;
    const next = pinchStep(s, p.step, p.lo, p.hi, p.base);
    const stepped = next !== p.step;
    p.step = next;
    const by = this.#hold === null || mid === null ? null : this.#hold.moved(mid);
    if (this.#still()) {
      if (stepped) this.#onStep?.(next);
      else this.#hold?.lays();
      return;
    }
    this.#show(pinchShown(s, p.base, p.lo, p.hi), by);
  }

  /** The fingers lifted: the pinch's step (null: no pinch), laid out now, the phone eased into it from where the fingers
   *  left it (`after`); eased back where it is the size they began at. */
  end(): number | null {
    const p = this.#pinch;
    this.#pinch = null;
    if (!p) return null;
    if (this.#still()) return p.step;
    const hold = this.#hold;
    if (p.step === p.base) {
      if (hold === null) this.#back();
      else {
        // no larger or smaller, but moved perhaps
        this.before(true);
        this.#release();
        this.after(() => {
          hold.lays();
        });
      }
      return p.step;
    }
    this.#waits = setTimeout(() => {
      this.#waits = null;
      this.#back();
    }, HOLD_MS);
    this.#onStep?.(p.step);
    return p.step;
  }

  /** The holder eased back to the phone's own size, then as it was. */
  #back(): void {
    const host = this.#host;
    if (!host || (host.style.scale === "" && host.style.translate === "")) {
      this.#release();
      return;
    }
    host.style.transition = "scale var(--dur) var(--ease-out), translate var(--dur) var(--ease-out)";
    host.style.scale = "";
    host.style.translate = "";
    host.addEventListener(
      "transitionend",
      () => {
        if (this.#pinch === null) this.#release();
      },
      { once: true },
    );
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
