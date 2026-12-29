// SPDX-License-Identifier: MPL-2.0
// The desktop's shell of the running phone (`docs/architecture/ui.md`, the shells), on the kit's frame: the top bar
// (`./PhoneTopBar.tsx`); the menu at the stage's left, its rail (`../menu/MenuRail.tsx`) and panel
// (`../menu/MenuPanel.tsx`), the panel sliding in from under the rail and back (its room taken and given back at the
// start of both; wider under the comfortable density from 1280 px); on a narrower window the rail with the panel as a
// modal drawer beside it, and on a window too narrow or short for the rail that drawer with its own rail, opened from
// the top bar; the stage; and the status bar (`./DesktopStatusBar.tsx`) with the stage's controls at its end (the View
// menu and the size control, folded where the bar has no room). The tablet's is the same with finger-sized menu sheets
// (`./TabletShell.tsx`).

import { XIcon } from "lucide-react";
import { Activity, Fragment, useLayoutEffect, useState, type CSSProperties, type RefObject } from "react";

import { Button } from "@ngfxe/ui-kit/components/button";
import { SlidePanel, usePresence } from "@ngfxe/ui-kit/components/motion";
import { Sheet, SheetClose, SheetContent, SheetDescription, SheetTitle } from "@ngfxe/ui-kit/components/sheet";
import { AppFrame } from "@ngfxe/ui-kit/frame/AppFrame";
import { cn } from "@ngfxe/ui-kit/utils";

import { TOP_STEPS } from "../../../shared/layout/barHeights";
import { panelWidth } from "../../../shared/layout/shell";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import { BarSep, StatusBarEnd } from "../../chrome";
import { stageControls } from "../registry/stage";
import { StageItem } from "./StageItem";
import { DesktopStatusBar } from "./DesktopStatusBar";
import { MenuPanel } from "../menu/MenuPanel";
import { MenuRail } from "../menu/MenuRail";
import { useMenuClosed } from "../menu/useMenuClosed";
import { PhoneTopBar } from "./PhoneTopBar";
import type { ShellProps } from "./shellProps";

/** Where the drawer starts below the top bar (`../../../shared/layout/barHeights.ts`: the bar's height and the safe
 *  area above it). */
const UNDER_TOP_BAR = `calc(var(--spacing) * ${String(TOP_STEPS)} + var(--safe-top))`;

/** Where the drawer stands beside the rail (the rail's width and the left safe area). */
const BESIDE_RAIL = "calc(var(--chrome-rail) + var(--safe-left))";

/** How far the bars standing over the stage (the immersive view's) reach into it while they are back: the top bar's
 *  and the status bar's heights as drawn, so the menu stands between them (they would hide its heads); none while they
 *  stand in their rows or are away. */
function useBarsReach(
  over: boolean,
  away: boolean,
  top: RefObject<HTMLDivElement | null>,
  bottom: RefObject<HTMLDivElement | null>,
): { top: number; bottom: number } {
  const [reach, setReach] = useState({ top: 0, bottom: 0 });
  useLayoutEffect(() => {
    const t = top.current;
    const b = bottom.current;
    if (!over || t === null || b === null) return;
    const measure = () => {
      setReach((r) =>
        r.top === t.offsetHeight && r.bottom === b.offsetHeight ? r : { top: t.offsetHeight, bottom: b.offsetHeight },
      );
    };
    measure();
    if (typeof ResizeObserver !== "function") return;
    const watch = new ResizeObserver(measure);
    watch.observe(t);
    watch.observe(b);
    return () => {
      watch.disconnect();
    };
  }, [over, top, bottom]);
  return over && !away ? reach : { top: 0, bottom: 0 };
}

/** The desktop's shell; `tablet`: a tablet's, its top bar's menus finger-sized sheets. */
export function DesktopShell({
  phone,
  stage,
  overlays,
  focus,
  focusStage,
  hover,
  bars,
  immersive,
  barsTop,
  barsBottom,
  tablet = false,
}: ShellProps & { tablet?: boolean }) {
  const store = useAppStore();
  const menu = useApp((s) => s.menu);
  const { menu: mode, bar, widePanel } = useShellLayout();
  const closed = useMenuClosed(focusStage);
  const docked = mode === "dock";
  const shown = docked ? menu.panelOpen : menu.sheetOpen;
  // the docked panel, shown and while it slides away: its room set at once as it comes and given back once gone (the
  // stage laid out once, never frame by frame)
  const panel = usePresence(docked && menu.panelOpen);
  // in full screen the phone stands alone: the menu's panel folded, and its rail away until the panel is asked for. The
  // same entries come back with the top bar
  const alone = immersive !== undefined;
  useLayoutEffect(() => {
    if (!alone) return;
    store.getState().foldPanel(true);
    return () => {
      store.getState().foldPanel(false);
    };
  }, [store, alone]);
  // in the immersive view the menu stands between the bars while they are back, so they hide none of its heads
  const reach = useBarsReach(bars.at === "over", bars.away, barsTop, barsBottom);
  const between: CSSProperties | undefined =
    bars.at === "over"
      ? { paddingTop: `${String(reach.top)}px`, paddingBottom: `${String(reach.bottom)}px` }
      : undefined;
  return (
    <AppFrame
      bars={bars.at}
      away={bars.away}
      topRef={barsTop}
      bottomRef={barsBottom}
      data-shell={tablet ? "tablet" : "desktop"}
      data-immersive={immersive}
      top={<PhoneTopBar phone={phone} toggle={mode === "sheet"} shown={shown} touch={tablet} />}
      start={
        // the menu: its rail, and its panel beside it while docked; on a narrower window the rail alone, the panel a
        // sheet over the page. The rail has its own ground and edge, the panel's slot none (the stage's ground shows
        // until the panel stands in it)
        docked ? (
          <aside
            className={cn("relative flex min-h-0 shrink-0", alone && !panel.present && "hidden")}
            style={{
              ...between,
              ...(panel.open ? { width: `calc(${panelWidth(widePanel)} + var(--safe-left))` } : {}),
            }}
            aria-label="Menu"
          >
            <MenuRail shown={menu.panelOpen} focusStage={focusStage} />
            {/* the panel slides in from under the rail as it is shown and back as it is hidden (its room taken and
                given back at the start of both; leaving, it slides over the stage), ground, edge, scrollbar and content
                moving as one; kept on the page while hidden (React's `Activity`: drawn ahead, no effects, out of the
                layout), so showing it is no mount and its slide starts at once */}
            <Activity mode={panel.present ? "visible" : "hidden"}>
              <SlidePanel presence={panel} exit="overlay" className="flex-1">
                <div className="flex min-h-0 min-w-0 flex-1 border-r" data-panel-edge="">
                  <MenuPanel focus={focus} kept={!panel.present} />
                </div>
              </SlidePanel>
            </Activity>
          </aside>
        ) : mode === "rail" ? (
          <div className={cn("flex min-h-0 shrink-0", alone && !menu.sheetOpen && "hidden")} style={between}>
            <MenuRail shown={menu.sheetOpen} focusStage={focusStage} />
          </div>
        ) : null
      }
      stage={stage}
      bottom={
        // the menu's drawer over the bar's start (a narrower window's): the bar's words past its edge
        <DesktopStatusBar
          hover={hover}
          joined
          drawer={docked || !menu.sheetOpen ? null : mode === "rail" ? "rail" : "sheet"}
        />
      }
      bottomEnd={
        <StatusBarEnd>
          {stageControls("end", { phone }).map((c, i) => (
            <Fragment key={c.id}>
              {i > 0 ? <BarSep /> : null}
              <StageItem control={c} phone={phone} compact={!bar.size} place="end" />
            </Fragment>
          ))}
        </StatusBarEnd>
      }
      overlays={
        <>
          {docked ? null : (
            <Sheet
              open={menu.sheetOpen}
              onOpenChange={(o) => {
                store.getState().setSheet(o);
              }}
            >
              <SheetContent
                side="left"
                aria-label="Menu"
                // below the top bar (while in sight), beside the page's rail where it stands (inert under the scrim):
                // the docked panel's place and width, no second rail; its close in the panel's head
                inset={{ top: bars.away ? undefined : UNDER_TOP_BAR, start: mode === "rail" ? BESIDE_RAIL : undefined }}
                close={false}
                className={
                  mode === "rail"
                    ? "w-[calc(var(--chrome-panel)-var(--chrome-rail))]"
                    : "w-[min(var(--chrome-panel),calc(100%-2.5rem))]"
                }
                onOpenAutoFocus={(e) => {
                  // the section shown, not the first control
                  const body = (e.currentTarget as HTMLElement | null)?.querySelector<HTMLElement>(
                    "[data-section-body]",
                  );
                  if (!body) return;
                  e.preventDefault();
                  body.focus({ preventScroll: true });
                }}
                onCloseAutoFocus={(e) => {
                  e.preventDefault();
                  closed();
                }}
              >
                <SheetTitle className="sr-only">Menu</SheetTitle>
                <SheetDescription className="sr-only">
                  The running phone&apos;s actions, configuration, status, keys, snapshots and log
                </SheetDescription>
                <div className="flex min-h-0 flex-1">
                  {mode === "rail" ? null : <MenuRail shown focusStage={focusStage} />}
                  <MenuPanel
                    focus={focus}
                    actions={
                      <SheetClose asChild>
                        <Button variant="ghost" size="icon-bar" aria-label="Close" data-menu-close="">
                          <XIcon />
                        </Button>
                      </SheetClose>
                    }
                  />
                </div>
              </SheetContent>
            </Sheet>
          )}
          {overlays}
        </>
      }
    />
  );
}
