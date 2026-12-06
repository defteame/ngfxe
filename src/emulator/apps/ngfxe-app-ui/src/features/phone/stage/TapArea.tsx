// SPDX-License-Identifier: MPL-2.0
// The stage's area, and on an iPhone the tap's label (`../../../core/haptics.ts`: the tap's tick). A page there ticks
// only by a trusted click on a native switch during the person's gesture, and a scripted click is not trusted; so the
// area is a label holding a hidden switch, and a finger's tap click as it lifts is the label's to forward. It forwards
// only after a tap that pressed a key with the tick wanted (`takeTap`); otherwise the switch is disabled before the
// label's action, and a disabled control takes no click. A tap on a control (a button, a select) is never forwarded: a
// label leaves its interactive content alone. The forwarded click stops at the switch, which is disabled again. Hidden
// (`visibility: hidden`), the switch is never hit, focused or read out. Elsewhere the area is a plain box.

import { useEffect, useRef, type HTMLAttributes, type ReactNode, type Ref } from "react";

import { useAppStore } from "../../../store/context";

/** The stage's area: a box, or where `lift` (an iPhone's switch ticks at the tap) the tap's label. */
export function TapArea({
  lift,
  ref,
  children,
  ...rest
}: { lift: boolean; ref: Ref<HTMLDivElement>; children: ReactNode } & HTMLAttributes<HTMLDivElement>) {
  const store = useAppStore();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const el = input.current;
    if (!el) return;
    el.setAttribute("switch", "");
    el.disabled = true;
    // the forwarded click is the switch's alone, the switch disabled until the next key's tap
    const stop = (e: Event) => {
      e.stopPropagation();
      el.disabled = true;
    };
    el.addEventListener("click", stop);
    return () => {
      el.removeEventListener("click", stop);
    };
  }, [lift]);
  if (!lift) {
    return (
      <div ref={ref} {...rest}>
        {children}
      </div>
    );
  }
  return (
    <label
      // the area's box as the div's: the same layout, measures and fingers
      ref={ref as unknown as Ref<HTMLLabelElement>}
      {...(rest as HTMLAttributes<HTMLLabelElement>)}
      data-tap-tick=""
      onPointerDownCapture={() => {
        // a finger came down: an earlier tap that never gave its click (a hold, a scroll) ticks nothing now
        store.getState().takeTap();
      }}
      onClickCapture={(e) => {
        const el = input.current;
        if (el && e.target !== el) el.disabled = !store.getState().takeTap();
      }}
    >
      <input
        ref={input}
        type="checkbox"
        aria-hidden="true"
        className="pointer-events-none invisible absolute size-px"
        data-tap-switch=""
      />
      {children}
    </label>
  );
}
