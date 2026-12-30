// SPDX-License-Identifier: MPL-2.0
// The kit's motion for a page's own parts, on the motion tokens (durations 0 under reduced motion, so states come at
// once): transforms and opacity alone; a layout changes once, at a motion's start, never frame by frame.
//
// - `usePresence`, `SlidePanel`: a panel beside a rail that slides out from under it when shown and back when hidden.
//   Its room changes once, at the start: it takes its room at once; leaving with `exit="overlay"` it gives the room
//   back at once and slides away over it. Clipped at its slot's edge; inert as it leaves.
// - `Reveal`: a panel's content fading in when what it shows changes (`id`), not on first show or re-render.
// - `SlideMark`: the mark under the current button of a row or column (`aria-current`), moving to the next one rather
//   than jumping; placed at once where it first shows, its place read without forcing a layout. A neutral fill with no
//   line (`--nav-current`): navigation takes no hue, here as on a link to the page shown.
// - `Stow`: a part that slides away towards an edge inside its own box, which keeps its size (nothing around it
//   moves), inert while away (a bar hidden to its tab).
// - `Turn`: an icon turned half round (a chevron showing which way its control goes).
// - `flip`: a box whose size or place changed, laid over its old box and eased into its own in one transform
//   (`motionMs`, `motionEase` read the tokens as the page has them).

import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type AnimationEvent,
  type ComponentProps,
  type ReactNode,
  type RefObject,
} from "react";

import { boxOf } from "../frame";
import { cn } from "../utils";

/** How often, in ms, a leaving part checks whether its animation still plays, in case its end never comes (held
 *  animations, a part already gone). */
const LEAVE_MS = 600;

/** A duration token's value now, ms (`--dur-size` → 220; 0 under reduced motion, or where the page has none). */
export function motionMs(token: string, el: Element = document.documentElement): number {
  if (typeof getComputedStyle !== "function") return 0;
  const v = getComputedStyle(el).getPropertyValue(token).trim();
  const n = Number.parseFloat(v);
  if (!Number.isFinite(n)) return 0;
  return v.endsWith("ms") ? n : v.endsWith("s") ? n * 1000 : n;
}

/** A curve token's value now (`--ease-out` → its cubic-bezier), else `ease-out`. */
export function motionEase(token: string, el: Element = document.documentElement): string {
  if (typeof getComputedStyle !== "function") return "ease-out";
  return getComputedStyle(el).getPropertyValue(token).trim() || "ease-out";
}

/**
 * Lays a box whose layout changed over its old box (`first`) and eases it into its own: one transform from its top
 * left, on `duration` and `easing`; nothing where it did not move, under reduced motion, or without animations. `last`:
 * its own box, in the directions `first` is in; where that is what it draws in a box of its own, `origin` is that
 * drawing's top left in the box, CSS pixels.
 * Returns the animation, to cancel; its end leaves no style behind.
 */
export function flip(
  el: HTMLElement | SVGElement,
  first: DOMRect,
  {
    duration = "--dur-size",
    easing = "--ease-out",
    last = boxOf(el),
    origin = [0, 0],
  }: { duration?: string; easing?: string; last?: DOMRect; origin?: readonly [number, number] } = {},
): Animation | null {
  const ms = motionMs(duration);
  if (ms <= 0 || typeof el.animate !== "function" || last.width <= 0 || first.width <= 0) return null;
  const k = first.width / last.width;
  const dx = first.left - last.left;
  const dy = first.top - last.top;
  if (Math.abs(k - 1) < 0.001 && Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) return null;
  const transformOrigin = origin.map((v) => (v === 0 ? "0" : `${String(v)}px`)).join(" ");
  return el.animate(
    [
      { transformOrigin, transform: `translate(${String(dx)}px, ${String(dy)}px) scale(${String(k)})` },
      { transformOrigin, transform: "none" },
    ],
    { duration: ms, easing: motionEase(easing) },
  );
}

/** A part shown and leaving (`usePresence`). */
export interface Presence {
  /** Shown, or leaving: drawn. */
  present: boolean;
  /** Shown. */
  open: boolean;
  /** Shown or hidden since it was first drawn: it moves (drawn shown at first, it stands there at once). */
  moved: boolean;
  /** Its element (to see whether it leaves with an animation). */
  ref: RefObject<HTMLDivElement | null>;
  /** Its leaving's end (its animation's). */
  left: () => void;
}

/** A part shown while `open` and kept while it leaves, gone at its animation's end (at once where there is none, as in
 *  a test's page). */
export function usePresence(open: boolean): Presence {
  const [leaving, setLeaving] = useState(false);
  const [was, setWas] = useState(open);
  const [moved, setMoved] = useState(false);
  const ref = useRef<HTMLDivElement | null>(null);
  // closed after being shown: leaving, until its animation ends
  if (was !== open) {
    setWas(open);
    setLeaving(!open);
    setMoved(true);
  }
  const left = useCallback(() => {
    setLeaving(false);
  }, []);
  useLayoutEffect(() => {
    if (!leaving) return;
    const el = ref.current;
    // nothing to play: gone now
    if (el === null || typeof el.getAnimations !== "function" || el.getAnimations().length === 0) {
      setLeaving(false);
      return;
    }
    const t = setInterval(() => {
      if (!el.isConnected || el.getAnimations().every((a) => a.playState !== "running")) left();
    }, LEAVE_MS);
    return () => {
      clearInterval(t);
    };
  }, [leaving, left]);
  return { present: open || leaving, open, moved, ref, left };
}

/** A panel that slides in from its rail's side (`side`) and out: `presence`, its `usePresence`; `exit="overlay"` gives
 *  its room back as it starts to leave and slides away over it (positioned in its slot's parent, the rail's column);
 *  otherwise it keeps its room until gone. Its box clips the slide and never scrolls (`overflow-clip`): a control
 *  brought into view is its scroller's to scroll, so the panel's head never leaves the top. */
export function SlidePanel({
  presence,
  side = "left",
  exit = "in-place",
  className,
  style,
  children,
  ...props
}: ComponentProps<"div"> & { presence: Presence; side?: "left" | "right"; exit?: "in-place" | "overlay" }) {
  const { open, moved, ref, left } = presence;
  const root = useRef<HTMLDivElement>(null);
  // where it stands while shown (its parent's own pixels), kept to stand there as it leaves
  const kept = useRef<{ left: number; top: number; width: number; height: number } | null>(null);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el || exit !== "overlay") return;
    if (open) {
      // shown (again): in its place in the flow
      for (const k of ["position", "left", "top", "width", "height", "zIndex", "flex"] as const) el.style[k] = "";
      const keep = () => {
        kept.current = { left: el.offsetLeft, top: el.offsetTop, width: el.offsetWidth, height: el.offsetHeight };
      };
      keep();
      const ro = typeof ResizeObserver === "function" ? new ResizeObserver(keep) : undefined;
      ro?.observe(el);
      return () => {
        ro?.disconnect();
      };
    }
    // leaving: taken out of the flow where it stood, before the frame that gives its room back is drawn
    const at = kept.current;
    if (at === null) return;
    Object.assign(el.style, {
      position: "absolute",
      left: `${String(at.left)}px`,
      top: `${String(at.top)}px`,
      width: `${String(at.width)}px`,
      height: `${String(at.height)}px`,
      zIndex: "var(--z-chrome)",
      flex: "none",
    });
    return undefined;
  }, [open, exit]);
  return (
    <div
      ref={root}
      data-slot="slide-panel"
      data-leaving={!open ? "" : undefined}
      className={cn("flex min-h-0 min-w-0 overflow-clip", className)}
      style={style}
      {...props}
    >
      <div
        ref={ref}
        data-state={open ? "open" : "closed"}
        inert={!open}
        className={cn(
          "flex min-h-0 min-w-0 flex-1",
          moved &&
            "data-[state=open]:animate-in data-[state=open]:duration-(--dur-panel) data-[state=open]:ease-(--ease-spring)",
          "data-[state=closed]:animate-out data-[state=closed]:duration-(--dur-panel-out) data-[state=closed]:ease-(--ease-in) data-[state=closed]:fill-mode-forwards",
          moved &&
            (side === "left"
              ? "data-[state=closed]:slide-out-to-left data-[state=open]:slide-in-from-left"
              : "data-[state=closed]:slide-out-to-right data-[state=open]:slide-in-from-right"),
        )}
        onAnimationEnd={(e: AnimationEvent<HTMLDivElement>) => {
          if (e.target === e.currentTarget && !open) left();
        }}
      >
        {children}
      </div>
    </div>
  );
}

/** A panel's content, fading in when `id` (what it shows) changes; still on first draw and re-render. */
export function Reveal({ id, className, ...props }: ComponentProps<"div"> & { id: string }) {
  const [first] = useState(id);
  // what it shows has changed since it was first drawn: each change after comes in
  const [changed, setChanged] = useState(false);
  if (id !== first && !changed) setChanged(true);
  return (
    <div
      key={id}
      data-slot="reveal"
      className={cn(changed && "animate-in duration-(--dur) ease-(--ease-out) fade-in-0", className)}
      {...props}
    />
  );
}

/** The mark under the parent's current button (`aria-current`; none: no mark), moving to the next one marked. The
 *  parent is positioned and the buttons after the mark stand over it. Placed at once where it first shows. */
export function SlideMark({ className }: { className?: string }) {
  const mark = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const m = mark.current;
    const host = m?.parentElement;
    if (!m || !host) return;
    let frame = 0;
    let settled = 0;
    const place = () => {
      frame = 0;
      const at = host.querySelector<HTMLElement>('[aria-current="true"]');
      if (at === null) {
        m.hidden = true;
        m.removeAttribute("data-placed");
        return;
      }
      // the marked button's box in its parent's own pixels (its offsets: no transform of its own)
      let x = 0;
      let y = 0;
      for (let e: HTMLElement | null = at; e && e !== host; e = e.offsetParent as HTMLElement | null) {
        x += e.offsetLeft;
        y += e.offsetTop;
      }
      m.hidden = false;
      m.style.width = `${String(at.offsetWidth)}px`;
      m.style.height = `${String(at.offsetHeight)}px`;
      m.style.transform = `translate(${String(x)}px, ${String(y)}px)`;
      // first placed: its motion only from the next change on
      if (!m.hasAttribute("data-placed") && settled === 0) {
        settled = requestAnimationFrame(() => {
          settled = requestAnimationFrame(() => {
            settled = 0;
            m.setAttribute("data-placed", "");
          });
        });
      }
    };
    const later = () => {
      if (frame === 0) frame = requestAnimationFrame(place);
    };
    place();
    const mo = typeof MutationObserver === "function" ? new MutationObserver(later) : undefined;
    mo?.observe(host, { subtree: true, attributes: true, attributeFilter: ["aria-current"] });
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(later) : undefined;
    ro?.observe(host);
    return () => {
      mo?.disconnect();
      ro?.disconnect();
      cancelAnimationFrame(frame);
      cancelAnimationFrame(settled);
    };
  }, []);
  return (
    <span
      ref={mark}
      aria-hidden="true"
      data-slot="slide-mark"
      className={cn(
        "pointer-events-none absolute top-0 left-0 rounded-md bg-nav-current data-placed:transition-transform data-placed:duration-(--dur) data-placed:ease-(--ease-out)",
        className,
      )}
    />
  );
}

/** A part that goes away towards `edge` while not `shown`, its box keeping its size, inert while away:
 *  `away="slide"` slides it out of its box (clipped, a box that never scrolls: a bar hidden to its tab), `away="fade"`
 *  fades it a few pixels towards the edge (for what floats, its shadow unclipped). Away on the panels' quick-in curve,
 *  back on their spring. */
export function Stow({
  shown,
  edge = "bottom",
  away = "slide",
  className,
  children,
  ...props
}: Omit<ComponentProps<"div">, "children"> & {
  shown: boolean;
  edge?: "bottom" | "right" | "left";
  away?: "slide" | "fade";
  children: ReactNode;
}) {
  const slide = away === "slide";
  return (
    <div
      data-slot="stow"
      data-away={shown ? undefined : ""}
      className={cn(slide && "overflow-clip", className)}
      {...props}
    >
      <div
        data-shown={shown ? "" : undefined}
        inert={!shown}
        className={cn(
          "transition-[translate,opacity] duration-(--dur-panel-out) ease-(--ease-in) data-shown:duration-(--dur-panel) data-shown:ease-(--ease-spring)",
          slide ? "size-full" : "flex flex-col items-end",
          !shown &&
            (slide
              ? { bottom: "translate-y-full", right: "translate-x-full", left: "-translate-x-full" }[edge]
              : cn("opacity-0", { bottom: "translate-y-2", right: "translate-x-2", left: "-translate-x-2" }[edge])),
        )}
      >
        {children}
      </div>
    </div>
  );
}

/** An icon turned half round while `turned`: a chevron that says which way its control goes. */
export function Turn({ turned, children }: { turned: boolean; children: ReactNode }) {
  return (
    <span
      data-slot="turn"
      data-turned={turned ? "" : undefined}
      aria-hidden="true"
      className="inline-flex transition-transform duration-(--dur) ease-(--ease-out) data-turned:rotate-180"
    >
      {children}
    </span>
  );
}
