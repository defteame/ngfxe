// SPDX-License-Identifier: MPL-2.0
// The phone's size on the stage (`../../../model/skin/size.ts`):
// - the size control at the end of the bar under the stage, `[−] [Fit ▾] [+]`, a group named *Screen size*: a step
//   smaller, the size's name (Fit, Real or ≈ Real, `N×`) opening its menu, a step larger; the bar's quiet controls (the
//   kit's `bar` buttons). Folded into one button, the steps first in its menu, where the bar cannot hold it whole
//   (`barShape`);
// - the gestures over the stage: two fingers pinched or spread have the phone follow them about its display, and as they
//   lift it is laid out at the step they reached and eased into it (`./sizeMotion.ts`); Ctrl with the wheel, or a
//   trackpad's pinch, steps the size too (the browser's zoom kept from the stage);
// - the real size's step the view measures from the skin's millimetres and the screen's density (the desktop app's
//   monitor, else the browser's best guess: `../../../model/skin/density.ts`).
//
// A finger on a key (in its touch area, `../../../model/skin/touch.ts`) is the key's, whatever other fingers do: two
// fingers on two keys hold both. A second finger down off the keys begins a pinch, which lets go of every held key and
// takes the fingers that come down while it lasts; the stage keeps the page's pinch-zoom from it (the bars keep
// theirs). A finger rocking the navigation key (`../PhoneUi.tsx`) doesn't scroll a phone larger than the stage.

import { ChevronDownIcon, MinusIcon, PlusIcon } from "lucide-react";
import { useEffect, useMemo, useRef, type RefObject } from "react";

import {
  Menu,
  MenuContent,
  MenuItem,
  MenuItemText,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuShortcut,
  MenuTrigger,
} from "@ngfxe/ui-kit/components/menu";
import { Button } from "@ngfxe/ui-kit/components/button";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { laidPointOf, pageZoomed } from "@ngfxe/ui-kit/frame";
import { inDesktop, monitorDpi } from "../../../core/env";
import type { Core, WindowCommand } from "../../../core/types";
import { isLarge } from "../../../model/skin/shownAs";
import { densityOf, hostOf, measured, type Density } from "../../../model/skin/density";
import { phoneHasCtrl, phoneHasLetters, shortcutOf, shortcutsShown } from "../../../model/input/shortcuts";
import type { Presenter } from "../../../model/skin/presenter";
import {
  fitTimes,
  isLeast,
  mostOf,
  realNear,
  realStep,
  shownTimes,
  sizeWords,
  WHEEL_STEP,
  type RealStep,
} from "../../../model/skin/size";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { closedEscape, useBarMenu } from "../menu/useBarMenu";
import { letGoAll, usePhoneUi, type PhoneUi } from "../PhoneUi";
import type { Room } from "../../../shared/layout/room";
import type { SizeMotion } from "./sizeMotion";

/** This screen's density, kept current: the desktop app's monitor DPI, else the browser's guess by its host (the
 *  screen's size in CSS pixels at `dpr`). */
export function useDensity(dpr: number): Density {
  const monitorDpi = useApp((s) => s.monitorDpi);
  return useMemo(() => {
    const s = typeof screen === "undefined" ? { width: 0, height: 0 } : screen;
    const host = typeof navigator === "undefined" ? "other" : hostOf(navigator);
    return densityOf({ width: s.width, height: s.height, dpr }, { monitorDpi, host });
  }, [monitorDpi, dpr]);
}

/** The screen the page is on, device pixels: its glass whole, whatever the window is of it (`room`, the stage's, read
 *  again with it); none known, 0. */
export function useGlass(room: Room): readonly [number, number] {
  return useMemo(() => {
    const s = typeof screen === "undefined" ? { width: 0, height: 0 } : screen;
    return [s.width * room.dpr, s.height * room.dpr];
  }, [room]);
}

/** The desktop app's raw monitor DPI kept in the store (`@ngfxe/core/desktop`'s `monitorDpi`): asked at start and again
 *  after a resize or a return to the front (it may be on another monitor); nothing in a browser. */
export function useMonitorDpi(): void {
  const store = useAppStore();
  useEffect(() => {
    if (!inDesktop()) return;
    let gone = false;
    let t: ReturnType<typeof setTimeout> | null = null;
    const ask = () => {
      void monitorDpi().then((dpi) => {
        if (!gone) store.getState().setMonitorDpi(dpi);
      });
    };
    const later = () => {
      if (t !== null) clearTimeout(t);
      t = setTimeout(ask, 300);
    };
    ask();
    window.addEventListener("resize", later);
    window.addEventListener("focus", later);
    return () => {
      gone = true;
      if (t !== null) clearTimeout(t);
      window.removeEventListener("resize", later);
      window.removeEventListener("focus", later);
    };
  }, [store]);
}

/** The real size's step for the presenter's scene on this screen (null: the skin has no measured size). */
export function useRealStep(
  presenter: Presenter,
  pose: number,
  views: readonly string[],
  dpr: number,
): RealStep | null {
  const density = useDensity(dpr);
  const perMm = useMemo(() => presenter.perMm({ pose, views }), [presenter, pose, views]);
  return useMemo(() => (perMm === null ? null : realStep(density.perMm / perMm, measured(density))), [perMm, density]);
}

/** The gestures over the stage's area: `step` a size smaller (-1) or larger (1) (the wheel's); a pinch stepped by
 *  `motion` from `scale`, up to `most`; `ui` the phone view's (held keys let go when a pinch begins). While the
 *  browser's own zoom has the page larger, two fingers and the wheel are the browser's: they bring the page back. */
export function useSizeGestures(
  area: RefObject<HTMLElement | null>,
  step: (dir: 1 | -1) => void,
  core: Core,
  ui: PhoneUi,
  motion: SizeMotion,
  scale: number,
  most: number,
): void {
  const latest = useRef({ step, ui, scale, most });
  useEffect(() => {
    latest.current = { step, ui, scale, most };
  });
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    // the fingers down (pointer ids) and whether they pinch: a finger landing on a key presses it; a second one off the
    // keys begins a pinch, during which no finger presses a key
    const fingers = new Set<number>();
    let pinching = false;
    const down = (e: PointerEvent) => {
      if (e.pointerType !== "touch") return;
      fingers.add(e.pointerId);
      const { ui } = latest.current;
      // while one is the pen on the phone's display, the others change no size
      const pen = ui.pen.display !== null;
      const p = laidPointOf(e);
      const at = [p.x, p.y, Math.min(e.width || 0, e.height || 0) / 2, e.target] as const;
      const onKey = ui.keyAt(...at) !== null || ui.navAt(...at) !== null;
      if (!pinching && (fingers.size < 2 || onKey || pen || pageZoomed())) return;
      e.preventDefault();
      e.stopPropagation();
      if (pinching) return;
      pinching = true;
      letGoAll(core, latest.current.ui);
    };
    const up = (e: PointerEvent) => {
      fingers.delete(e.pointerId);
      if (fingers.size >= 2) return;
      pinching = false;
      // here too, not only by the touches' own end (`ended`): what a finger came down on may be gone from the page by now,
      // and with it every word of that touch
      motion.end();
    };
    // the pinch: the two touches' distance is the size's (`motion`), wherever they are
    const apart = (t: TouchList) => {
      const a = t[0] && laidPointOf(t[0]);
      const b = t[1] && laidPointOf(t[1]);
      return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0;
    };
    // the stage scrolls (a phone larger than it)
    const scrolls = () => {
      const s = el.querySelector("[data-phone-scroll]");
      return s !== null && (s.scrollWidth > s.clientWidth || s.scrollHeight > s.clientHeight);
    };
    const touch = (e: TouchEvent) => {
      // a finger that rocks the navigation key or is the pen scrolls nothing; where nothing scrolls a rocking one's
      // moves are left alone, or an iPhone's tap that wanders a little would give no click, so no tick
      const { rocks, pen } = latest.current.ui;
      const keeps = pen.display !== null || (rocks.size > 0 && scrolls());
      if (e.type === "touchmove" && e.cancelable && keeps) e.preventDefault();
      if (e.touches.length < 2 || pageZoomed()) return;
      // neither the stage scrolled nor the page zoomed by two fingers on the stage; two on keys hold them, no pinch
      if (e.cancelable) e.preventDefault();
      if (!pinching) return;
      // a third finger ends the pinch at the step it reached: the two that stay begin another from their own distance
      if (e.touches.length > 2) {
        motion.end();
        return;
      }
      const d = apart(e.touches);
      if (!motion.pinching) motion.begin(d, latest.current.scale, 1, latest.current.most);
      else motion.follow(d);
    };
    // the fingers lifted (or taken from the stage): the size is the pinch's step
    const ended = (e: TouchEvent) => {
      if (e.touches.length >= 2 || !motion.pinching) return;
      motion.end();
    };
    // the page left with the fingers down (another app, a call's own window): no word of them comes any more
    const left = () => {
      fingers.clear();
      pinching = false;
      motion.end();
    };
    const hidden = () => {
      if (document.hidden) left();
    };
    // Ctrl and the wheel, or a trackpad's pinch (a wheel with Ctrl): the browser's zoom kept from the stage
    let wheeled = 0;
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey || pageZoomed()) return;
      e.preventDefault();
      const px = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaMode === 2 ? e.deltaY * 400 : e.deltaY;
      wheeled -= px;
      if (Math.abs(wheeled) < WHEEL_STEP) return;
      latest.current.step(wheeled > 0 ? 1 : -1);
      wheeled = 0;
    };
    // Safari's own pinch of the page
    const gesture = (e: Event) => {
      if (!pageZoomed()) e.preventDefault();
    };
    el.addEventListener("pointerdown", down, { capture: true });
    window.addEventListener("pointerup", up, { capture: true, passive: true });
    window.addEventListener("pointercancel", up, { capture: true, passive: true });
    el.addEventListener("touchstart", touch, { passive: false });
    el.addEventListener("touchmove", touch, { passive: false });
    el.addEventListener("touchend", ended, { passive: true });
    el.addEventListener("touchcancel", ended, { passive: true });
    window.addEventListener("blur", left);
    document.addEventListener("visibilitychange", hidden);
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("gesturestart", gesture);
    return () => {
      el.removeEventListener("pointerdown", down, { capture: true });
      window.removeEventListener("pointerup", up, { capture: true });
      window.removeEventListener("pointercancel", up, { capture: true });
      el.removeEventListener("touchstart", touch);
      el.removeEventListener("touchmove", touch);
      el.removeEventListener("touchend", ended);
      el.removeEventListener("touchcancel", ended);
      window.removeEventListener("blur", left);
      document.removeEventListener("visibilitychange", hidden);
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("gesturestart", gesture);
    };
  }, [area, core, motion]);
}

/** What the menu says of the real size where the screen's density is not measured. */
export const APPROXIMATE = "Approximate on this screen.";

/** The size control for the running phone; `compact`: folded into one button (its menu holding the steps) where the bar
 *  has no room for it whole. */
export function SizeControl({ phone, compact = false }: { phone: PhoneSession; compact?: boolean }) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const shortcuts = useApp((s) => s.shortcuts);
  const phones = { ctrl: useApp(phoneHasCtrl), letters: useApp(phoneHasLetters) };
  const sc = (c: WindowCommand) => shortcutOf(shortcutsShown(shortcuts, phones), c);
  /** A menu's row's shortcut, where the command has one. */
  const hint = (c: WindowCommand) => {
    const key = sc(c);
    return key === undefined ? null : <MenuShortcut>{key}</MenuShortcut>;
  };
  const real = phone.measure?.real ?? null;
  // close up the display is always as large as its page lets it be: the control says so and stays where it is, so that
  // the bar's other controls do too
  const fixed = useApp((s) => isLarge(s.shownNow));
  // the real size measured: the desktop app's monitor gave its DPI
  const exact = useApp((s) => s.monitorDpi !== null);
  const times = shownTimes(phone.size, phone.scale, phone.measure);
  const least = isLeast(phone.size, phone.scale, phone.measure);
  const most = mostOf(phone.measure);
  const words = fixed ? "Fit" : sizeWords(phone.size, times, real);
  const act = () => store.getState();
  const bar = useBarMenu();
  const tip = (what: string, key: string | undefined) => (key === undefined ? what : `${what} (${key})`);
  const value = phone.size === "fit" || phone.size === "real" ? phone.size : "";
  return (
    <div
      role="group"
      aria-label="Screen size"
      data-size-control=""
      className="flex shrink-0 items-center gap-0.5"
      onKeyDown={(e) => {
        if (closedEscape(e)) {
          e.preventDefault();
          ui.focusStage();
        }
      }}
    >
      {compact ? null : (
        <Tip tip={tip("Smaller screen", sc("zoom-out"))}>
          <Button
            variant="ghost"
            size="icon-bar"
            aria-label="Smaller screen"
            data-size-step="-1"
            disabled={fixed || least}
            onClick={(e) => {
              act().runCommand("zoom-out");
              // a pointer's click: the keyboard back to the phone
              if (e.detail > 0) ui.focusStage();
            }}
          >
            <MinusIcon aria-hidden="true" />
          </Button>
        </Tip>
      )}
      {/* the kit's menu: a dropdown under a pointer, an action sheet under a finger */}
      <Menu>
        <MenuTrigger>
          <Button
            variant="ghost"
            size="bar"
            disabled={fixed}
            aria-label={`Size: ${words}${phone.size === "fit" && !fixed ? ` (${times}×)` : ""}`}
            data-size-words={words}
            data-size-compact={compact ? "" : undefined}
            {...bar.button}
          >
            <span className="tabular-nums">{words}</span>
            <ChevronDownIcon aria-hidden="true" />
          </Button>
        </MenuTrigger>
        <MenuContent title="Screen size" side="top" align="end" onCloseAutoFocus={bar.onCloseAutoFocus}>
          {compact ? (
            <>
              {/* folded: the steps here, first in the menu */}
              <MenuItem
                disabled={phone.scale >= most}
                onSelect={() => {
                  act().runCommand("zoom-in");
                }}
              >
                <PlusIcon aria-hidden="true" />
                Larger screen
                {hint("zoom-in")}
              </MenuItem>
              <MenuItem
                disabled={least}
                onSelect={() => {
                  act().runCommand("zoom-out");
                }}
              >
                <MinusIcon aria-hidden="true" />
                Smaller screen
                {hint("zoom-out")}
              </MenuItem>
              <MenuSeparator />
            </>
          ) : null}
          <MenuRadioGroup
            value={value}
            onValueChange={(v) => {
              if (v === "fit" || v === "real") act().setScale(v);
            }}
          >
            {/* each size's scale beside its name; a size that is off says why on its second line */}
            <MenuRadioItem value="fit">
              <span className="min-w-0 flex-1">
                Fit
                {phone.measure ? (
                  <span className="text-muted-foreground tabular-nums"> {`${String(fitTimes(phone.measure))}×`}</span>
                ) : null}
              </span>
              {hint("zoom-fit")}
            </MenuRadioItem>
            <MenuRadioItem value="real" disabled={real === null}>
              {real === null ? (
                <MenuItemText title="Real size" note="not measured" />
              ) : (
                <span className="min-w-0 flex-1">
                  Real size
                  <span className="text-muted-foreground tabular-nums">
                    {` ${realNear(real) ? "" : "≈ "}${String(real.n)}×`}
                  </span>
                </span>
              )}
            </MenuRadioItem>
          </MenuRadioGroup>
          {exact ? null : (
            <>
              <MenuSeparator />
              <p className="max-w-64 px-2 py-1.5 text-note text-muted-foreground" data-size-note="">
                {APPROXIMATE}
              </p>
            </>
          )}
        </MenuContent>
      </Menu>
      {compact ? null : (
        <Tip tip={tip("Larger screen", sc("zoom-in"))}>
          <Button
            variant="ghost"
            size="icon-bar"
            aria-label="Larger screen"
            data-size-step="1"
            disabled={fixed || phone.scale >= most}
            onClick={(e) => {
              act().runCommand("zoom-in");
              if (e.detail > 0) ui.focusStage();
            }}
          >
            <PlusIcon aria-hidden="true" />
          </Button>
        </Tip>
      )}
    </div>
  );
}
