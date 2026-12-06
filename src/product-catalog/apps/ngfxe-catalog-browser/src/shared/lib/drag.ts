// SPDX-License-Identifier: MPL-2.0
// A pointer drag from a press: the element pressed takes the pointer, so the drag follows it past the element's edge
// and ends wherever it is let go.

/** A press that may start a drag (a React or a DOM pointer event). */
interface Press {
  currentTarget: EventTarget & Element;
  pointerId: number;
  clientX: number;
  clientY: number;
}

/** Follows a drag from `e` until it is let go or cancelled: `move` with the distance from the press, then `end`
 *  (`dropped` false where the drag was cancelled). */
export function dragFrom(e: Press, move: (dx: number, dy: number) => void, end?: (dropped: boolean) => void): void {
  const el = e.currentTarget;
  const x0 = e.clientX;
  const y0 = e.clientY;
  el.setPointerCapture(e.pointerId);
  const onMove = (ev: Event) => {
    const p = ev as PointerEvent;
    move(p.clientX - x0, p.clientY - y0);
  };
  const onEnd = (ev: Event) => {
    el.removeEventListener("pointermove", onMove);
    el.removeEventListener("pointerup", onEnd);
    el.removeEventListener("pointercancel", onEnd);
    end?.(ev.type === "pointerup");
  };
  el.addEventListener("pointermove", onMove);
  el.addEventListener("pointerup", onEnd);
  el.addEventListener("pointercancel", onEnd);
}
