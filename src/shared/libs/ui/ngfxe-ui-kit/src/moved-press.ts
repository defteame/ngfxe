// SPDX-License-Identifier: MPL-2.0
// A press belongs to the control it went down on, also where the window takes another size under it. A device's
// keyboard comes or goes and the page is laid out anew in the room that is left, so a button pressed just then stands
// elsewhere as the finger lifts. The browser sends the click to what lies there now, or to what holds both, and the
// button never acts; of a finger's tap it sends the mouse's events there first, on which a tab or a menu acts. Here the
// click goes to the button, and nothing else sees any of it.
//
// So it is too where the button moves between the finger's lifting on it and the click. A device's keyboard composes the
// word being typed: as the press takes the focus from the field, the browser puts the word in and scrolls back to the
// field, which may stand far from the button (a dialog's in a low window).
//
// Everything else stays as the browser has it: a pointer that slid off its control (the way to give a press up), a
// list that scrolls under the pointer, a control gone or switched off meanwhile, a click by the keyboard.

import { boxOf, pointOf, windowSize } from "./frame";
import { byFinger, byNoPointer, SLOP_PX } from "./tap";

/** What acts on a click. A field isn't one: it has the keyboard from the press's down. */
const CONTROL = 'button, a[href], summary, label, [role="button"], [role="option"], [role="menuitem"]';

/** How long after the window's new size the page may still move a control for it, ms: the field being typed in comes into
 *  view later than the keyboard does, by half a second and more on a slow device. */
const SETTLES_MS = 1000;

interface Press {
  control: HTMLElement | SVGElement;
  finger: boolean;
  /** Where the pointer went down, on the page, and the window's size then. */
  x: number;
  y: number;
  width: number;
  height: number;
  /** The window had just taken that size. */
  settling: boolean;
  /** The pointer has lifted, and the control was still under it: whatever moves it from then on, the press was its own. */
  lifted: boolean;
}

/** Whether a point of the page is on the control. */
function on(control: Element, x: number, y: number): boolean {
  const r = boxOf(control);
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}

/** Whether the mouse's event `e`, of the press `p`, came to another place only because the control moved from under a
 *  pointer that kept still: for the window's new size, or once the pointer had lifted. */
function astray(p: Press, e: MouseEvent, win: Window): boolean {
  if (!(e.target instanceof Node) || p.control.contains(e.target)) return false;
  const size = windowSize(win);
  if (!p.settling && !p.lifted && size.width === p.width && size.height === p.height) return false;
  const at = pointOf(e);
  if (Math.hypot(at.x - p.x, at.y - p.y) > SLOP_PX) return false;
  return p.control.isConnected && !p.control.matches(":disabled") && !on(p.control, p.x, p.y);
}

/** Gives a window's presses to the controls they went down on; `besides` are those that act as the pointer comes down,
 *  which a click tells nothing. Returns the rule's removal. */
export function keepPresses(besides: string, win: Window = window): () => void {
  let press: Press | null = null;
  let sized = Number.NEGATIVE_INFINITY;
  const resize = () => {
    sized = win.performance.now();
  };
  const down = (e: PointerEvent) => {
    press = null;
    if (e.button !== 0 || !e.isPrimary || !(e.target instanceof Element)) return;
    const control = e.target.closest<HTMLElement | SVGElement>(CONTROL);
    if (control === null || control.matches(besides)) return;
    const settling = win.performance.now() - sized < SETTLES_MS;
    press = { control, finger: byFinger(e), ...pointOf(e), ...windowSize(win), settling, lifted: false };
  };
  const up = (e: PointerEvent) => {
    if (press !== null && e.isPrimary) press.lifted = on(press.control, press.x, press.y);
  };
  const cancel = () => {
    press = null;
  };
  const stop = (e: Event) => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  // a mouse's own come as they are: its down was the control's, and its up may end what that began
  const mouse = (e: MouseEvent) => {
    if (press?.finger !== true || !astray(press, e, win)) return;
    stop(e);
    // as the browser does with the control a tap is on
    if (e.type === "mousedown") press.control.focus({ preventScroll: true });
  };
  const click = (e: MouseEvent) => {
    // a script's click, and the one given to the control below, find no press
    const p = press;
    press = null;
    if (p === null || byNoPointer({ detail: e.detail, nativeEvent: e }) || !astray(p, e, win)) return;
    stop(e);
    p.control.dispatchEvent(new PointerEvent("click", e));
  };
  win.addEventListener("resize", resize);
  win.addEventListener("pointerdown", down, true);
  win.addEventListener("pointerup", up, true);
  win.addEventListener("pointercancel", cancel, true);
  win.addEventListener("mousedown", mouse, true);
  win.addEventListener("mouseup", mouse, true);
  win.addEventListener("click", click, true);
  return () => {
    win.removeEventListener("resize", resize);
    win.removeEventListener("pointerdown", down, true);
    win.removeEventListener("pointerup", up, true);
    win.removeEventListener("pointercancel", cancel, true);
    win.removeEventListener("mousedown", mouse, true);
    win.removeEventListener("mouseup", mouse, true);
    win.removeEventListener("click", click, true);
  };
}
