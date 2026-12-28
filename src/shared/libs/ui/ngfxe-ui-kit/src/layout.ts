// SPDX-License-Identifier: MPL-2.0
// The layout model: what kind of window and pointer the page is in, the one place a component may ask (the kit's
// responsive components and an app's shells; never a feature: `docs/architecture/ui.md`). One injectable `Layout`:
//
// - density: `compact` with a fine pointer on a window 1,024 px wide or more, else `comfortable`, the rule the theme's
//   CSS applies (`@ngfxe/ui-tokens`' `CONDITIONS`), so a component that reads it agrees with what is drawn;
// - pointer: whether a fine one is present (mouse, touchpad, pen), whether the primary one is a finger (44 px
//   targets), whether it hovers (a tooltip is a hint there; under a finger never the only label);
// - viewport: `phone`, a phone-shaped window (under 640 px wide, or under 500 px tall under a finger: dialogs dock at
//   the bottom, menus are sheets), else `large`;
// - orientation: `landscape` (wider than tall) or upright.
//
// The answers come from `matchMedia` and, for the orientation, from how the page lies in the window (`./frame.ts`: a
// turned page is wide in an upright window, and phone-shaped both ways), through one external store, so every reader
// agrees and re-renders together; a `LayoutProvider` sets a layout on a subtree, whole or in part (a test, the
// gallery's boards, a host that knows better than the media). A presentation is chosen when an overlay opens and kept
// until it closes (`usePresentation`).

import {
  createContext,
  createElement,
  useContext,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
  type Ref,
  type RefCallback,
} from "react";

import { onFrame, pageTurned } from "./frame";

export type Density = "compact" | "comfortable";

/** What the page's pointers can do. */
export interface Pointer {
  /** A fine pointer is there (`any-pointer: fine`: a mouse, a touchpad, a pen). */
  fine: boolean;
  /** The primary pointer is a finger's (`pointer: coarse`): its targets 44 px. */
  coarse: boolean;
  /** The primary pointer hovers (`hover: hover`). */
  hover: boolean;
}

/** The window's class: a phone-shaped window, or a larger one. */
export type Viewport = "phone" | "large";

/** The page upright (as tall as wide, or taller) or on its side. */
export type Orientation = "portrait" | "landscape";

export interface Layout {
  density: Density;
  pointer: Pointer;
  viewport: Viewport;
  orientation: Orientation;
}

/** A layout given in part (a provider's): what it names, over the page's (or an enclosing provider's). */
export interface LayoutPart {
  density?: Density;
  pointer?: Partial<Pointer>;
  viewport?: Viewport;
  orientation?: Orientation;
}

/** The media queries behind each answer (`compact` is `@ngfxe/ui-tokens`' `CONDITIONS.compact`; `phone` is also the
 *  kit's `phone:` variant). */
export const QUERIES = {
  compact: "(any-pointer: fine) and (min-width: 1024px)",
  fine: "(any-pointer: fine)",
  coarse: "(pointer: coarse)",
  hover: "(hover: hover)",
  phone: "(max-width: 639.98px), (max-height: 499.98px) and (pointer: coarse)",
  landscape: "(orientation: landscape)",
  /** a large window (a desktop's, a large touch screen's): a finger's menu anchors at its trigger there */
  wide: "(min-width: 1024px)",
} as const;

/** A page with no media to ask (a server's render, a document without `matchMedia`): a desktop's window. */
export const DESKTOP_LAYOUT: Layout = {
  density: "compact",
  pointer: { fine: true, coarse: false, hover: true },
  viewport: "large",
  orientation: "landscape",
};

/** Whether two layouts say the same. */
export function sameLayout(a: Layout, b: Layout): boolean {
  return (
    a.density === b.density &&
    a.viewport === b.viewport &&
    a.orientation === b.orientation &&
    a.pointer.fine === b.pointer.fine &&
    a.pointer.coarse === b.pointer.coarse &&
    a.pointer.hover === b.pointer.hover
  );
}

/** The layout a window's media say; a desktop's where it has none to ask. */
export function readLayout(win: Partial<Pick<Window, "matchMedia">> | null = media()): Layout {
  const ask = win?.matchMedia;
  if (typeof ask !== "function") return DESKTOP_LAYOUT;
  const is = (q: string) => ask.call(win, q).matches;
  return {
    density: is(QUERIES.compact) ? "compact" : "comfortable",
    pointer: { fine: is(QUERIES.fine), coarse: is(QUERIES.coarse), hover: is(QUERIES.hover) },
    viewport: is(QUERIES.phone) ? "phone" : "large",
    orientation: pageTurned() || is(QUERIES.landscape) ? "landscape" : "portrait",
  };
}

/** A layout with a part laid over it. */
export function withLayout(l: Layout, part: LayoutPart | null): Layout {
  if (part === null) return l;
  return {
    density: part.density ?? l.density,
    pointer: { ...l.pointer, ...part.pointer },
    viewport: part.viewport ?? l.viewport,
    orientation: part.orientation ?? l.orientation,
  };
}

let current: Layout | null = null;
const listeners = new Set<() => void>();
/** Follows the page's frame no more. */
let unframe = (): void => undefined;

function media(): Pick<Window, "matchMedia"> | null {
  return typeof window !== "undefined" && typeof window.matchMedia === "function" ? window : null;
}

function subscribe(f: () => void): () => void {
  listeners.add(f);
  const win = media();
  if (listeners.size === 1) {
    unframe = onFrame(changed);
    if (win) for (const q of Object.values(QUERIES)) win.matchMedia(q).addEventListener("change", changed);
  }
  return () => {
    listeners.delete(f);
    if (listeners.size === 0) {
      unframe();
      if (win) for (const q of Object.values(QUERIES)) win.matchMedia(q).removeEventListener("change", changed);
    }
  };
}

function changed(): void {
  current = readLayout();
  for (const f of listeners) f();
}

function snapshot(): Layout {
  const now = readLayout();
  if (current === null || !sameLayout(current, now)) current = now;
  return current;
}

const Given = createContext<LayoutPart | null>(null);
const Portal = createContext<HTMLElement | null>(null);

/** The layout the window's media say, as the kit's CSS variants (`phone:`, `landscape:`) see it, whatever a provider
 *  gives: for markup that must agree with what those variants draw. */
export function useWindowLayout(): Layout {
  return useSyncExternalStore(subscribe, snapshot, () => DESKTOP_LAYOUT);
}

/** The layout the page is in, with what enclosing `LayoutProvider`s give. */
export function useLayout(): Layout {
  const l = useSyncExternalStore(subscribe, snapshot, () => DESKTOP_LAYOUT);
  const given = useContext(Given);
  return useMemo(() => withLayout(l, given), [l, given]);
}

/** A subtree with a layout of its own (`layout`: whole, or a part over the enclosing one): a test without media, the
 *  gallery's boards, a host that knows the window better than its media. */
export function LayoutProvider({ layout, children }: { layout: LayoutPart; children: ReactNode }) {
  const outer = useContext(Given);
  const merged: LayoutPart =
    outer === null ? layout : { ...outer, ...layout, pointer: { ...outer.pointer, ...layout.pointer } };
  // one value while what it says is the same (its readers re-render only when it changes)
  const key = JSON.stringify(merged);
  const value = useMemo(() => JSON.parse(key) as LayoutPart, [key]);
  return createElement(Given.Provider, { value }, children);
}

/** Where the kit's overlays (menus, dialogs, sheets, tooltips) are put: the enclosing `DensityScope`'s own element,
 *  so they take its density's tokens, else the page's body (null). */
export function usePortalContainer(): HTMLElement | null {
  return useContext(Portal);
}

/** Overlays opened from inside a modal surface (a menu's action sheet in a sheet, a tooltip in a dialog) put into its
 *  own element (`el`): inside it they take its presses and its focus, where a portal beside it would stand under its
 *  page-wide block, unpressable, or a press on it would read as one outside and close it. */
export function PortalInto({ el, children }: { el: HTMLElement | null; children: ReactNode }) {
  const outer = useContext(Portal);
  return createElement(Portal.Provider, { value: el ?? outer }, children);
}

/** `el` given to a ref of either kind; a callback's cleanup, if it returns one. */
function assign<T>(ref: Ref<T> | undefined, el: T | null): (() => void) | undefined {
  if (typeof ref === "function") return ref(el) ?? undefined;
  if (ref) ref.current = el;
  return undefined;
}

/** A modal surface's content ref (`theirs`, the caller's) that also keeps its element for `PortalInto`. */
export function useBoxRef<T extends HTMLElement>(theirs: Ref<T> | undefined): [RefCallback<T>, T | null] {
  const [box, setBox] = useState<T | null>(null);
  const ref = useMemo<RefCallback<T>>(
    () => (el) => {
      setBox(el);
      return assign(theirs, el);
    },
    [theirs],
  );
  return [ref, box];
}

/** A subtree with a density of its own (the gallery's boards, a test), so its tokens (`data-density`), what components
 *  read (`useLayout`) and where its overlays go agree; `phone` and `hover` may be set with it. */
export function DensityScope({
  density,
  phone,
  hover,
  children,
  className,
}: {
  density: Density;
  phone?: boolean;
  hover?: boolean;
  children: ReactNode;
  className?: string;
}) {
  const [el, setEl] = useState<HTMLElement | null>(null);
  const layout: LayoutPart = {
    density,
    ...(phone === undefined ? {} : { viewport: phone ? "phone" : "large" }),
    ...(hover === undefined ? {} : { pointer: { hover } }),
  };
  return createElement(LayoutProvider, {
    layout,
    children: createElement(
      Portal.Provider,
      { value: el },
      createElement("div", { "data-density": density, className, ref: setEl }, children),
    ),
  });
}

/** An overlay's presentation, chosen when it opens and kept while open (resizing under an open menu does not swap it
 *  for a sheet): `sheet` on a phone-shaped window, and under a finger on a window under 1024 px (a tablet held upright:
 *  the sheet near the thumb); else `popover`, anchored at its trigger, its rows a finger's target under a finger (on a
 *  large touch screen a sheet would stand far from the trigger, as iPadOS anchors its menus at regular widths). */
export function usePresentation(open: boolean): "popover" | "sheet" {
  const l = useLayout();
  const wide =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia(QUERIES.wide).matches
      : true;
  const now: "popover" | "sheet" = l.viewport === "phone" || (!l.pointer.hover && !wide) ? "sheet" : "popover";
  const [kept, setKept] = useState({ open, as: now });
  if (kept.open !== open) setKept({ open, as: now });
  return open && kept.open ? kept.as : now;
}
