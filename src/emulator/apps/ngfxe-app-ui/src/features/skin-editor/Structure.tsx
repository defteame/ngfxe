// SPDX-License-Identifier: MPL-2.0
// The skin editor's Structure panel, at the canvas's left (its head is the side panel's, `./Panels.tsx`), in two parts,
// as a design tool shows its pages above the layers of the page shown. Above, **the skin part** (`./PackageTree.tsx`):
// the skin, its looks and each picture look's views; pressing a look's or view's row shows it on the canvas. It scrolls
// on its own, in half the panel at most (a little over a third under a finger, whose rows are taller, so the view part
// keeps its rows in sight on a tablet), its rows whole where that share holds them; in the panel's column, a splitter under it sets its height (kept in
// this browser, `skinPanelSizes`; a double-click puts this back). Below, **the view part**: what the view shown places,
// by the phone's names (`./Checklist.tsx`). Both scrollers keep a scrollbar's room, so the two trees' ends line up, and
// fade at an edge with more beyond. Read-only (a phone's window) the editor shows neither: the breadcrumb switches the
// look and view there. On its rail while the properties stand over the canvas, the panel comes back with both
// scrollers where they stood, if the same look and view are shown; any other time it opens at their top.

import { useLayoutEffect, useRef, useState, type RefObject } from "react";

import { Splitter } from "@ngfxe/ui-kit/components/splitter";
import { focusRoom } from "@ngfxe/ui-kit/focus-room";

import { cn } from "@ngfxe/ui-kit/utils";

import { Checklist } from "./Checklist";
import { PackageTree } from "./PackageTree";
import { panelsOverOf } from "./Panels";
import { useSessionStore, type Session } from "./session";
import { useTarget } from "./target";

/** Where the two scrollers stood as the panel went to its rail for the properties over the canvas, with the look and
 *  view shown then, by session: taken once, as it comes back. */
const parked = new WeakMap<Session, { look: number; view: number; skin: number; list: number }>();

/** The least the skin part and the view part keep beside the splitter between them, CSS pixels. */
export const SKIN_PART_LEAST_PX = 64;
export const VIEW_PART_LEAST_PX = 160;

/** The element `box`'s height as it is laid out, kept as it changes; null until it has one. */
function useHeight(box: RefObject<HTMLElement | null>): number | null {
  const [height, setHeight] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (el === null) return undefined;
    const measure = () => {
      const h = el.clientHeight;
      setHeight(h > 0 ? h : null);
    };
    measure();
    if (typeof ResizeObserver !== "function") return undefined;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      ro.disconnect();
    };
  }, [box]);
  return height;
}

/** The skin part's height as its splitter left it (null: its own), and its change, where the panel is in its column. */
export interface SkinPartSize {
  readonly kept: number | null;
  readonly onSize: (px: number | null) => void;
}

export function Structure({ readOnly = false, skinPart }: { readOnly?: boolean; skinPart?: SkinPartSize | undefined }) {
  const finger = useTarget().control !== undefined;
  const session = useSessionStore();
  const part = useRef<HTMLElement>(null);
  const skin = useRef<HTMLDivElement>(null);
  // the skin part's height as its splitter left it, within its least and what leaves the view part its least
  const column = skinPart !== undefined;
  const kept = skinPart?.kept ?? null;
  const whole = useHeight(part);
  const shown = useHeight(skin);
  const most = whole === null ? null : Math.max(SKIN_PART_LEAST_PX, whole - VIEW_PART_LEAST_PX);
  const sized =
    !column || kept === null ? null : Math.max(SKIN_PART_LEAST_PX, most === null ? kept : Math.min(most, kept));
  useLayoutEffect(() => {
    const [box, top] = [part.current, skin.current];
    const list = () => box?.querySelector<HTMLElement>('[data-skin-checklist] [role="tree"]') ?? null;
    const was = parked.get(session);
    parked.delete(session);
    const at = session.getState().view;
    if (was?.look === at.look && was.view === at.view) {
      if (top !== null) top.scrollTop = was.skin;
      const l = list();
      if (l !== null) l.scrollTop = was.list;
    }
    return () => {
      // kept only on the way to the rail while the properties stand over the canvas (`./SkinEditor.tsx`)
      if (!panelsOverOf(session).getState().right) return;
      const now = session.getState().view;
      parked.set(session, { ...now, skin: top?.scrollTop ?? 0, list: list()?.scrollTop ?? 0 });
    };
  }, [session]);
  return (
    <section
      ref={part}
      aria-labelledby="ngfxe-skin-structure"
      className="flex min-h-0 flex-1 flex-col"
      data-skin-structure=""
    >
      <div
        ref={skin}
        {...focusRoom}
        className={cn(
          "shrink-0 scroll-fade scroll-py-6 scroll-gutter overflow-auto px-1.5 py-1",
          // in a column, the splitter under it draws its line
          !column && "border-b border-border",
          sized !== null ? undefined : finger ? "max-h-1/3" : "max-h-1/2",
        )}
        style={sized === null ? undefined : { height: sized }}
        data-skin-package-part=""
      >
        <PackageTree />
      </div>
      {skinPart !== undefined ? (
        <Splitter
          label="Resize the skin part"
          orientation="horizontal"
          value={sized ?? shown ?? SKIN_PART_LEAST_PX}
          min={SKIN_PART_LEAST_PX}
          max={most ?? Math.max(SKIN_PART_LEAST_PX, sized ?? shown ?? 0)}
          onChange={(px) => {
            skinPart.onSize(px);
          }}
          onReset={() => {
            skinPart.onSize(null);
          }}
        />
      ) : null}
      <Checklist readOnly={readOnly} />
    </section>
  );
}
