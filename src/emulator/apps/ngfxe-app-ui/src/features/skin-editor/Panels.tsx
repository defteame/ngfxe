// SPDX-License-Identifier: MPL-2.0
// The editor's side panels: the structure at the canvas's left, the properties at its right, each open in its column or
// folded to a rail as the person left it (`skinPanels`, kept in this browser), as long as the canvas keeps
// `CANVAS_LEAST_PX` beside them (`panelsLaidOut`; the structure first). Where a panel cannot stand in a column it opens
// from its rail over the canvas, takes the focus, and closes when a row of it is acted on (`usePanelDone`), by Close,
// Escape or its rail's button. Ctrl+\ folds or opens both. Folded or shown by its button from the keyboard, a panel
// hands the focus to the button that takes that button's place; a pointer's press leaves the focus be. A panel in its
// column is as wide as the person dragged its splitter (`skinPanelSizes`, kept in this browser; a double-click puts the
// editor's own back), within its least and most and never leaving the canvas less than its least (`columnWidths`); a
// panel over the canvas, or on its rail, has no splitter.

import { PanelLeftCloseIcon, PanelLeftOpenIcon, PanelRightCloseIcon, PanelRightOpenIcon, XIcon } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { useStore } from "zustand";
import { createStore, type StoreApi } from "zustand/vanilla";

import { Button } from "@ngfxe/ui-kit/components/button";
import { PanelHeader } from "@ngfxe/ui-kit/components/panel-header";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";

import { useSessionStore, type Session } from "./session";

/** What a panel opened over the canvas does once a row of it is acted on: it closes (nothing, where it stands in its
 *  column). */
export const PanelDone = createContext<() => void>(() => undefined);

/** The panel's close once a row of it is acted on, for its rows to call. */
export function usePanelDone(): () => void {
  return useContext(PanelDone);
}

export interface PanelsOver {
  readonly left: boolean;
  readonly right: boolean;
}

const overs = new WeakMap<Session, StoreApi<PanelsOver>>();

/** The panels shown over the canvas in the session `s` (made the first time they are asked for): this page's alone. */
export function panelsOverOf(s: Session): StoreApi<PanelsOver> {
  let v = overs.get(s);
  if (v === undefined) {
    v = createStore<PanelsOver>(() => ({ left: false, right: false }));
    overs.set(s, v);
  }
  return v;
}

export function usePanelsOver(): PanelsOver {
  return useStore(panelsOverOf(useSessionStore()));
}

/** Each panel's column, its rail, and the least the canvas keeps beside them, CSS pixels: the structure 16rem and
 *  the properties 17rem below a 1440 px editor, wider from 1440 and 1920, and 2rem wider on a comfortable page from
 *  1440. */
export const PANEL_PX = { left: 256, right: 272 } as const;
export const RAIL_PX = 56;
export const CANVAS_LEAST_PX = 480;

/** The least and the most a panel's column is dragged to, CSS pixels. */
export const PANEL_LEAST_PX = { left: 200, right: 224 } as const;
export const PANEL_MOST_PX = 512;

/** Each panel's column's width in an editor `width` wide (null: not laid out yet), on a comfortable page or not. */
export function panelWidths(width: number | null, comfortable = false): { left: number; right: number } {
  const w = width ?? 0;
  const grow = (w >= 1920 ? 64 : w >= 1440 ? 32 : 0) + (comfortable && w >= 1440 ? 32 : 0);
  // a comfortable page under 1440: the structure widened by up to 2rem where the canvas's least allows
  const room = w - (w >= 1024 ? PANEL_PX.right : RAIL_PX) - CANVAS_LEAST_PX - PANEL_PX.left;
  const left = comfortable && w < 1440 ? Math.max(0, Math.min(32, room)) : grow;
  return { left: PANEL_PX.left + left, right: PANEL_PX.right + grow };
}

/** Whether the canvas keeps its least beside the panels in their columns (`left`, `right`) and the others' rails, in an
 *  editor `width` wide (null: not laid out yet). */
function canvasKeeps(width: number | null, left: boolean, right: boolean, comfortable: boolean): boolean {
  const px = panelWidths(width, comfortable);
  return width === null || width - (left ? px.left : RAIL_PX) - (right ? px.right : RAIL_PX) >= CANVAS_LEAST_PX;
}

export interface PanelsLaidOut {
  readonly left: "column" | "rail";
  readonly right: "column" | "rail";
}

/** How the panels stand in an editor `width` wide (null: not laid out yet), given what was left open: an open panel
 *  stands in its column where the canvas keeps its least beside it (the structure first), else on its rail. */
export function panelsLaidOut(
  width: number | null,
  open: { readonly left: boolean; readonly right: boolean },
  comfortable = false,
): PanelsLaidOut {
  const left = open.left && canvasKeeps(width, true, false, comfortable);
  const right = open.right && canvasKeeps(width, left, true, comfortable);
  return { left: left ? "column" : "rail", right: right ? "column" : "rail" };
}

/** Whether a folded panel could stand in its column now (the structure wherever it fits alone; the properties beside
 *  the structure as it stands). */
export function columnFits(
  width: number | null,
  side: "left" | "right",
  laid: PanelsLaidOut,
  comfortable = false,
): boolean {
  return side === "left"
    ? canvasKeeps(width, true, false, comfortable)
    : canvasKeeps(width, laid.left === "column", true, comfortable);
}

/** Each panel's width as it stands (`laid`: a column's as the person sized it, `wanted`, null the editor's own; a
 *  rail's), within its least and most, and both leaving the canvas its least: where they would not (the editor made
 *  narrower), each gives back what it was widened past the editor's own, the properties first. Also how wide each
 *  column could be dragged beside the other as it stands (its splitter's most). */
export function columnWidths(
  width: number | null,
  laid: PanelsLaidOut,
  wanted: { readonly left: number | null; readonly right: number | null },
  comfortable = false,
): { left: number; right: number; most: { left: number; right: number } } {
  const own = panelWidths(width, comfortable);
  const sized = (side: "left" | "right") =>
    laid[side] === "column"
      ? Math.round(Math.min(PANEL_MOST_PX, Math.max(PANEL_LEAST_PX[side], wanted[side] ?? own[side])))
      : RAIL_PX;
  let left = sized("left");
  let right = sized("right");
  const room = width === null ? Infinity : width - CANVAS_LEAST_PX;
  let over = left + right - room;
  for (const side of ["right", "left"] as const) {
    if (over <= 0 || laid[side] !== "column") continue;
    const now = side === "left" ? left : right;
    const back = Math.max(0, Math.min(over, now - Math.min(now, own[side])));
    if (side === "left") left -= back;
    else right -= back;
    over -= back;
  }
  const most = (side: "left" | "right", other: number) =>
    Math.max(PANEL_LEAST_PX[side], Math.min(PANEL_MOST_PX, Math.floor(room - other)));
  return { left, right, most: { left: most("left", right), right: most("right", left) } };
}

/** The element `box`'s width as it is laid out, kept as it changes; null until it has one. */
export function useWidth(box: RefObject<HTMLElement | null>): number | null {
  const [width, setWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (el === null) return undefined;
    const measure = () => {
      const w = el.clientWidth;
      setWidth(w > 0 ? w : null);
    };
    measure();
    if (typeof ResizeObserver !== "function") return undefined;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => {
      ro.disconnect();
    };
  }, [box]);
  return width;
}

/** The keys that fold both panels (`./SkinEditor.tsx`). */
const FOLD_KEYS = "Ctrl+\\";

/** A side panel: in its column (`laid` "column"), or on its rail, whose button shows it over the canvas (`onOver`)
 *  or opens it in its column where it fits (`onShow`). */
export function SidePanel({
  side,
  name,
  title,
  titleId,
  width,
  laid,
  over,
  canStand,
  onShow,
  onOver,
  onFold,
  splitter,
  className,
  children,
}: {
  side: "left" | "right";
  name: string;
  title: string;
  titleId: string;
  width: number;
  laid: "column" | "rail";
  over: boolean;
  canStand: boolean;
  onShow: () => void;
  onOver: (open: boolean) => void;
  onFold: () => void;
  /** Its splitter beside the canvas, in its column alone. */
  splitter?: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  const left = side === "left";
  const edge = left ? "border-r" : "border-l";
  const opener = useRef<HTMLButtonElement>(null);
  const folder = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  // folded or shown by its button from the keyboard (a click of no pointer: `detail` 0): the focus on the button in
  // its place
  const handoff = useRef(false);
  const handing = (e: { readonly detail: number }) => {
    handoff.current = e.detail === 0;
  };
  useEffect(() => {
    if (!handoff.current) return;
    handoff.current = false;
    (laid === "column" ? folder.current : opener.current)?.focus({ preventScroll: true });
  }, [laid]);
  // opened over the canvas: the focus moves into it (its tree's row, else the panel, so no Close tooltip pops up over
  // the rail)
  useEffect(() => {
    if (!over) return;
    const into = panel.current?.querySelector<HTMLElement>('[role="treeitem"][tabindex="0"]') ?? panel.current;
    into?.focus({ preventScroll: true });
  }, [over]);
  /** Closed by its Close or Escape: the focus back on the rail's button that opened it. */
  const close = () => {
    onOver(false);
    opener.current?.focus();
  };
  const heading = <h2 id={titleId}>{title}</h2>;
  if (laid === "column")
    return (
      <aside
        className={cn("relative flex min-h-0 flex-col border-border bg-card", edge, className)}
        style={{ width }}
        data-panel={side}
      >
        <PanelHeader
          title={heading}
          actions={
            <Tip tip={`Fold ${name}`} note={FOLD_KEYS}>
              <Button
                ref={folder}
                variant="ghost"
                size="icon-sm"
                aria-label={`Fold ${name}`}
                onClick={(e) => {
                  handing(e);
                  onFold();
                }}
              >
                {left ? <PanelLeftCloseIcon /> : <PanelRightCloseIcon />}
              </Button>
            </Tip>
          }
        />
        {children}
        {splitter}
      </aside>
    );
  const Open = left ? PanelLeftOpenIcon : PanelRightOpenIcon;
  return (
    // its top edge drawn too: the top row's hairline alone all but vanishes over a ground of its colour
    <aside
      className={cn("relative flex min-h-0 flex-col border-t border-border bg-card", edge)}
      data-rail={side}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !over) return;
        e.stopPropagation();
        close();
      }}
    >
      {/* its button in a block as tall as a panel's head, where a column's fold button stands */}
      <div className="flex min-h-panel-head flex-col items-center justify-center px-1 py-1.5">
        <Tip tip={over ? `Close ${name}` : `Show ${name}`} side={left ? "right" : "left"}>
          <Button
            ref={opener}
            variant="ghost"
            size="icon-sm"
            aria-label={`Show ${name}`}
            aria-expanded={over}
            onClick={(e) => {
              if (!over && canStand) {
                handing(e);
                onShow();
              } else onOver(!over);
            }}
          >
            <Open />
          </Button>
        </Tip>
      </div>
      {over ? (
        <div
          className={cn(
            "absolute inset-y-0 z-(--z-chrome) flex flex-col border-edge bg-popover shadow-overlay outline-none",
            left ? "left-full border-r" : "right-full border-l",
          )}
          style={{ width }}
          data-panel-over={side}
          ref={panel}
          role="region"
          aria-label={name}
          tabIndex={-1}
        >
          <PanelHeader
            title={heading}
            actions={
              <Tip tip={`Close ${name}`} note="Esc">
                <Button variant="ghost" size="icon-sm" aria-label={`Close ${name}`} data-panel-close="" onClick={close}>
                  <XIcon />
                </Button>
              </Tip>
            }
          />
          <PanelDone
            value={() => {
              onOver(false);
            }}
          >
            {children}
          </PanelDone>
        </div>
      ) : null}
    </aside>
  );
}
