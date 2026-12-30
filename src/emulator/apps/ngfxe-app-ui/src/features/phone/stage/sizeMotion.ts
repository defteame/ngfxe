// SPDX-License-Identifier: MPL-2.0
// The phone's size in motion: the phone's box (`[data-phone-keys]`: scene, screen and stage lights as one element)
// eases from one size to the next, laid out only at a size's own scale, the screen crisp once still; its holder
// (`[data-scene-host]`) shows a pinch's hint.
// - One way between sizes: the size control's steps (1× to the largest, plus Fit and Real), whatever takes them
//   (stepper, View sheet and menu, palette, keys, wheel, two fingers). `before` takes the box's place as shown
//   (mid-motion too), the store lays it out at the new scale, and `after` lays the box over that place and eases it
//   into its own (the kit's `flip`, `--dur-size` on `--ease-out`). Where the stage scrolls, it is first scrolled so the
//   phone's display stands in its middle (`after`'s `recentre`): a size is about the display, not where the pointer is.
// - A pinch (`begin`, `follow`, `end`) never makes a free size: the fingers' distance ratio times `base` makes a scale,
//   and each time it passes the next threshold the size moves one step (`pinchStep`, with a margin against a hand's
//   tremor). Between steps the phone gives a few percent towards the fingers (`pinchHint`, about the display's centre);
//   at a step the hint waits for the step's layout, so the phone never changes size a frame early, and it settles back
//   when the fingers lift, nothing left on its holder.
// - A room changed by a person (the menu expanded or collapsed: `expect`): the same ease over the layout changes that
//   follow. A change the window alone makes (resized, turned) is immediate.
// - A box as large as its stage, whose display and keys are laid out in it (the drawn keys: `../closeup/CloseUp.tsx`),
//   gives these as its `parts`: each eases from its own old place, so the display grows while the keys beside it keep
//   their size.
// - While the box eases it is marked (`data-easing`) and the stage's dither is hidden, so the ease's layer is the
//   phone's size rather than the dither's (with the lights lit, on the 3220 at an iPhone's Fit, a 136 MiB layer at DPR
//   3). The dither's mean is the stage's colour, so nothing looks lighter or darker meanwhile.
// - Under reduced motion none of it: each step at once, no hint.

import { flip } from "@ngfxe/ui-kit/components/motion";
import { laidBoxOf } from "@ngfxe/ui-kit/frame";

/** How far past a step's half a pinch's scale must go to step (and back to step back), in scales. */
export const PINCH_MARGIN = 0.1;
/** The most a pinch's hint gives, a share of the phone's size. */
export const PINCH_GIVE = 0.04;
/** The longest a step's hint waits for the step's layout, ms. */
const HOLD_MS = 250;

/** The step a pinch's scale `s` stands at, from `step`: one step on past each threshold (half way to the next step,
 *  plus PINCH_MARGIN), within `lo`..`hi`. */
export function pinchStep(s: number, step: number, lo: number, hi: number): number {
  let n = step;
  while (n < hi && s >= n + 0.5 + PINCH_MARGIN) n++;
  while (n > lo && s <= n - 0.5 - PINCH_MARGIN) n--;
  return n;
}

/** The hint a pinch's scale `s` gives the phone shown at `step` (a factor about 1): towards the fingers by how far they
 *  have gone towards the next threshold, eased, never past PINCH_GIVE. */
export function pinchHint(s: number, step: number): number {
  return 1 + PINCH_GIVE * Math.tanh(((s - step) / (0.5 + PINCH_MARGIN)) * 1.5);
}

/** A point of the page (client pixels), or of a box (its own pixels). */
export interface Point {
  x: number;
  y: number;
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

/** The phone box's motion, for the box given it (`attach`). */
export class SizeMotion {
  readonly #still: () => boolean;
  readonly #onStep: ((n: number) => void) | undefined;
  #el: HTMLElement | null = null;
  #host: HTMLElement | null = null;
  #anchor: () => Point | null = () => null;
  #parts: (() => MovingPart[]) | null = null;
  #pinch: Pinch | null = null;
  #first: DOMRect | null = null;
  /** The parts' places, taken with the box's. */
  #places = new Map<Element, DOMRect>();
  #anims: Animation[] = [];
  /** The layout just done had its display put in the stage's middle by `after`. */
  #centred = false;
  #until = 0;
  /** While a person's change is under way, the box's place as the last frame drew it (`expect`). */
  #drawn: DOMRect | null = null;
  #frame = 0;
  /** A pinch's hint waiting for its step's layout, and since when. */
  #held: number | null = null;
  #heldAt = 0;

  /** `still`: the person asked for less motion; `onStep`: a pinch step taken (the store lays it out). */
  constructor(still: () => boolean, onStep?: (n: number) => void) {
    this.#still = still;
    this.#onStep = onStep;
  }

  /** The phone's box and its holder (null: none); `anchor`: the display's centre in the box's own pixels; `parts`: what
   *  moves in the box, where the box itself is as large as its stage. */
  attach(
    el: HTMLElement | null,
    host: HTMLElement | null = null,
    anchor: () => Point | null = () => null,
    parts: (() => MovingPart[]) | null = null,
  ): void {
    this.#el = el;
    this.#host = host;
    this.#anchor = anchor;
    this.#parts = parts;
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
      this.#drawn = laidBoxOf(this.#el) ?? null;
      this.#frame = this.expecting ? requestAnimationFrame(frame) : 0;
      if (this.#frame === 0) this.#drawn = null;
    };
    this.#frame = requestAnimationFrame(frame);
  }

  /** Whether a room change by a person is under way (`expect`). */
  get expecting(): boolean {
    return performance.now() < this.#until;
  }

  /** A size or room change is about to be laid out: the box's place now, as shown. */
  before(): void {
    const el = this.#el;
    if (!el || this.#first !== null) return;
    this.#first = this.#drawn ?? laidBoxOf(el);
    this.#places = new Map(this.#parts?.().map((p) => [p.el, p.box()]));
  }

  /** The new layout is in: the box laid over its old place and eased into its own (not under reduced motion), after
   *  `recentre` (the stage scrolled so the display is in its middle). A layout without `before` leaves the motion as it
   *  is. */
  after(recentre?: () => void): void {
    const el = this.#el;
    const first = this.#first;
    // a step's hint waiting for this layout: on the holder before the box's new place is read
    if (this.#held !== null) {
      this.#hint(this.#held);
      this.#held = null;
    }
    this.#centred = first !== null && recentre !== undefined;
    if (first === null) return;
    this.#first = null;
    for (const a of this.#anims.splice(0)) a.cancel();
    recentre?.();
    if (!el || this.#still()) return;
    const eased =
      this.#parts === null ? [flip(el, first, { last: laidBoxOf(el) })] : flipParts(this.#parts(), this.#places);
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

  /** A pinch begins: the fingers' distance, the scale shown, and the smallest and largest. */
  begin(d: number, from: number, lo: number, hi: number): void {
    if (d <= 0) return;
    this.#pinch = { d, base: from, step: from, lo, hi };
    const host = this.#host;
    const at = this.#anchor();
    if (host && at) {
      host.style.transition = "none";
      host.style.transformOrigin = `${String(at.x)}px ${String(at.y)}px`;
    }
  }

  /** The fingers moved: a step where their scale passed a threshold, the hint between. */
  follow(d: number): void {
    const p = this.#pinch;
    if (!p || d <= 0) return;
    const s = (p.base * d) / p.d;
    const next = pinchStep(s, p.step, p.lo, p.hi);
    const stepped = next !== p.step;
    p.step = next;
    const k = this.#still() ? 1 : pinchHint(s, p.step);
    // a step taken: its hint, and the moves before its layout, wait for that layout (`after`)
    if (stepped) this.#heldAt = performance.now();
    if (stepped || (this.#held !== null && performance.now() - this.#heldAt < HOLD_MS)) {
      this.#held = k;
      if (stepped) this.#onStep?.(next);
      return;
    }
    this.#held = null;
    this.#hint(k);
  }

  /** The fingers lifted: the pinch's step (null: no pinch), the hint eased back. */
  end(): number | null {
    const p = this.#pinch;
    this.#pinch = null;
    this.#held = null;
    const host = this.#host;
    if (host && host.style.scale !== "") {
      host.style.transition = "scale var(--dur) var(--ease-out)";
      host.style.scale = "";
      // back at its step: nothing of the hint left on the holder (no layer of its own, the screen crisp)
      host.addEventListener(
        "transitionend",
        () => {
          if (this.#pinch !== null) return;
          host.style.transition = "";
          host.style.transformOrigin = "";
        },
        { once: true },
      );
    }
    return p ? p.step : null;
  }

  #hint(k: number): void {
    const host = this.#host;
    if (host) host.style.scale = Math.abs(k - 1) < 0.0005 ? "" : String(k);
  }
}
