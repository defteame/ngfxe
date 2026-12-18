// SPDX-License-Identifier: MPL-2.0
// A press outside an open menu belongs to the menu: it closes the menu, and nothing under it sees the press (its down,
// release or click), for mouse and finger alike, as a tap outside the phone's menu sheet. Otherwise the press would
// reach what lay under the menu (a phone's key, a button) when the person only meant to close it. Inside counts any
// menu (`role="menu"`, with its submenus), a toast (it stands over the page clear of what is open, and its Dismiss,
// its action and its close take their press at once) and what the caller names (`inside`: a menu bar's titles, which
// switch menus).

/** The events of a gesture after its down that nothing under a closing menu sees. */
const REST = [
  "pointerup",
  "pointercancel",
  "mousedown",
  "mouseup",
  "click",
  "dblclick",
  "touchstart",
  "touchend",
] as const;

/** How long after its release a swallowed gesture's click may still come, ms; and how long it may last in all. */
const AFTER_UP_MS = 400;
const AT_MOST_MS = 3000;

/** The rest of a swallowed gesture kept from the page: until its click, or a moment after its release. */
function swallowRest(): void {
  let after: ReturnType<typeof setTimeout> | null = null;
  const stop = (e: Event) => {
    e.stopImmediatePropagation();
    // a touch's own events keep their default (a scroll the finger starts is the browser's)
    if (e.cancelable && !e.type.startsWith("touch")) e.preventDefault();
  };
  const end = () => {
    if (after !== null) clearTimeout(after);
    clearTimeout(most);
    for (const t of REST) window.removeEventListener(t, on, true);
  };
  const on = (e: Event) => {
    stop(e);
    if (e.type === "click") end();
    else if ((e.type === "pointerup" || e.type === "pointercancel") && after === null)
      after = setTimeout(end, AFTER_UP_MS);
  };
  const most = setTimeout(end, AT_MOST_MS);
  for (const t of REST) window.addEventListener(t, on, true);
}

/** Whether a press at `target` is inside an open menu, on a toast, or in what `inside` names. */
function within(target: EventTarget | null, inside: (el: Element) => boolean): boolean {
  return target instanceof Element && (target.closest('[role="menu"]') !== null || onToast(target) || inside(target));
}

/** Whether `target` is on a toast, which takes its own presses whatever is open. */
export function onToast(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest("[data-sonner-toaster]") !== null;
}

/**
 * While `open`, a press outside the menu closes it (`close`) and is swallowed whole. Listens in the window's capture
 * phase, before anything under the menu, starting from the next task so the press that opened the menu is not taken for
 * one outside it.
 */
export function outsidePress(close: () => void, inside: (el: Element) => boolean = () => false): () => void {
  const down = (e: PointerEvent) => {
    if (within(e.target, inside)) return;
    e.stopImmediatePropagation();
    e.preventDefault();
    swallowRest();
    close();
  };
  const t = setTimeout(() => {
    window.addEventListener("pointerdown", down, true);
  }, 0);
  return () => {
    clearTimeout(t);
    window.removeEventListener("pointerdown", down, true);
  };
}
