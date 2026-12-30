// SPDX-License-Identifier: MPL-2.0
// A section's body in the menu (the desktop's panel, the phone's sheet): the kit's well, scrolling inside itself, its
// sides aligned with its head's whatever room a scrollbar takes.

import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";

import { focusRoom } from "@ngfxe/ui-kit/focus-room";

/** The section's body: the kit's well surface (`data-surface`), under the head's hairline, scrolling inside itself. An
 *  edge hiding more says so (`globals.css`: a shade, never a mask, so a sticky card stays whole). Room for a scrollbar
 *  is always kept, so one appearing moves nothing; the content's right side is the pad less that room (`--gutter`,
 *  measured: none where a scrollbar floats over content), so both sides align with the head's. Two sentinels at the
 *  content's ends mark the edges as they come and go (an IntersectionObserver: nothing runs per scroll); no render. A
 *  control the keyboard focuses at an edge scrolls clear of it and of its shade, its ring whole (the kit's focus room,
 *  the scroller's padding). */
export function Scroller({ children }: { children: ReactNode }) {
  const well = useRef<HTMLDivElement>(null);
  const at = useRef<HTMLDivElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);
  // the scrollbar's room as this browser keeps it, before the first frame
  useLayoutEffect(() => {
    const root = at.current;
    if (root) root.style.setProperty("--gutter", `${Math.max(0, root.offsetWidth - root.clientWidth)}px`);
  }, []);
  useEffect(() => {
    const root = at.current;
    const on = well.current;
    const [a, b] = [top.current, end.current];
    if (!root || !on || !a || !b || typeof IntersectionObserver !== "function") return;
    const io = new IntersectionObserver(
      (seen) => {
        for (const e of seen)
          on.toggleAttribute(e.target === a ? "data-more-above" : "data-more-below", !e.isIntersecting);
      },
      { root, threshold: 0 },
    );
    io.observe(a);
    io.observe(b);
    return () => {
      io.disconnect();
    };
  }, []);
  return (
    <div ref={well} className="menu-well h-full" data-menu-well="" data-surface="well">
      <div
        ref={at}
        {...focusRoom}
        // what the keyboard's focus brings in stands clear of the edges' shades (16 px over, 24 under: `globals.css`)
        className="h-full scroll-pt-4 scroll-pb-6 [scrollbar-gutter:stable] scroll-down"
        data-menu-scroll=""
      >
        <div ref={top} className="h-0" aria-hidden="true" data-menu-edge="top" />
        <div
          // clipped at its sides: a button drawn back past the pad (`pull`) reaches into the scrollbar's room, and the
          // section would move sideways to show it as the keyboard goes to a control
          className="@container flex min-h-full flex-col overflow-x-clip pt-4 pr-[max(0px,calc(var(--spacing-pad)+var(--sheet-right,0px)-var(--gutter,0px)))] pb-6 pl-[calc(var(--spacing-pad)+var(--sheet-left,0px))]"
          data-menu-content=""
        >
          {children}
        </div>
        <div ref={end} className="h-0" aria-hidden="true" data-menu-edge="end" />
      </div>
    </div>
  );
}
