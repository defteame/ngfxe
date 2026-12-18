// SPDX-License-Identifier: MPL-2.0
// The running phone's view: its session drawn in one of three shells around one stage (`docs/architecture/ui.md`;
// `../../shared/layout/shell.ts` picks): the desktop's (`./shell/DesktopShell.tsx`: top bar, menu at the stage's left,
// status bar), the tablet's (`./shell/TabletShell.tsx`: the desktop's with finger-sized menus) and the phone's on a
// phone-shaped window (`./shell/PhoneShell.tsx`: one bar under the stage, the menu a sheet). The stage
// (`./stage/StageArea.tsx`) holds the scene the skin's presenter lays out (`../../model/skin/presenter.ts`; the views
// ticked side by side), alone in the room the menu leaves, as large as fits or a chosen size, its changes eased by one
// owner (`./stage/StageTransition.ts`). Also the dialogs (none holds the machine) and the failure view.
//
// The view holds the session's own state: the screen's canvas (the core's to draw on), the skin shown and its views,
// the keys each pointer holds, a finger's touch, the immersive view (`./immersive.ts`; `barsOf` rules every bar), and
// where the menu stands.
//
// Where typing goes: the stage carries `data-typing` while a key would go to the phone (`keyRoute.ts`'s rule, asked as
// the focus moves), and the face shows it as a glow round its outline (`./face/Face.module.css`).

import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";

import { seeHeldNotices, useHeldNotices, useToastsShown } from "@ngfxe/ui-kit/components/sonner";
import { overlayOpen } from "@ngfxe/ui-kit/overlay";

import { lcdStrengthOf } from "../../model/options/lcdStrength";
import { glassMargin } from "../../model/skin/layout";
import { PHONE, type Scene } from "../../model/skin/scene";
import { shownSkin } from "../../model/skin/shown";
import { touchHit, type Reach } from "../../model/skin/touch";
import { shownPose, shownViews } from "../../model/skin/views";
import { barsOf } from "../../shared/layout/shell";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp, useAppStore, useCore } from "../../store/context";
import type { PhoneSession } from "../../store/store";
import { StopAsk } from "../home";
import { KeymapEditor } from "../keymap";
import { AboutDialog } from "./dialogs/AboutDialog";
import { CallDialog } from "./dialogs/CallDialog";
import { MmsDialog } from "./dialogs/MmsDialog";
import { MmsSentDialog } from "./dialogs/MmsSentDialog";
import { OtaDialog } from "./dialogs/OtaDialog";
import { SmsDialog } from "./dialogs/SmsDialog";
import { SoundsDialog } from "./dialogs/SoundsDialog";
import { WaveDialog } from "./dialogs/WaveDialog";
import styles from "./face/Face.module.css";
import { barLift, PEEK_MS, useEscapeLeaves, useFullscreenLeft, useImmersive } from "./immersive";
import { menuFocus } from "./menu/menuFocus";
import { Failure } from "./panels/Failure";
import { PhoneUiContext, useStageTouch, type PhoneUi } from "./PhoneUi";
import { DesktopShell } from "./shell/DesktopShell";
import { PhoneShell } from "./shell/PhoneShell";
import { TabletShell } from "./shell/TabletShell";
import { useMonitorDpi } from "./stage/SizeControl";
import { StageArea } from "./stage/StageArea";
import { useStageTransition } from "./stage/StageTransition";
import { BandsContext, makeBands } from "./stage/toastBands";

export { LivePill } from "./meters/LivePill";

/** The screen's canvas: the core's to draw on (transferred), sized by the page. */
function makeCanvas(): HTMLCanvasElement {
  const c = document.createElement("canvas");
  c.className = styles.canvas ?? "";
  c.setAttribute("role", "img");
  c.setAttribute("aria-label", "The phone's screen");
  return c;
}

/** The dialogs: each follows its own part of the state, not every status report. */
const Overlays = memo(function Overlays({ focusStage }: { focusStage: () => void }) {
  return (
    <>
      <SmsDialog />
      <MmsDialog />
      <MmsSentDialog />
      <OtaDialog />
      <CallDialog />
      <AboutDialog />
      <SoundsDialog />
      <WaveDialog />
      <KeymapEditor onCloseFocus={focusStage} />
      <StopAsk />
      <Failure />
    </>
  );
});

/** Whether an element shows keyboard focus (`:focus-visible`: a keyboard's, not what a menu gives back to its title
 *  after a finger or mouse choice). */
function focusShown(el: Element | null): boolean {
  try {
    return el?.matches(":focus-visible") === true;
  } catch {
    return false;
  }
}

/** The immersive view's bars (`on`): away, and back over the stage for PEEK_MS at `showBars`, kept while an overlay is
 *  open, a toast shows (`toastShown`) or the bars have keyboard focus; `barsTop`, `barsBottom`: their holders. */
function useBarsPeek(on: boolean, toastShown: boolean) {
  const [peek, setPeek] = useState(false);
  const top = useRef<HTMLDivElement>(null);
  const bottom = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const later = useRef<() => void>(() => undefined);
  useEffect(() => {
    later.current = () => {
      const open = overlayOpen() || toastShown;
      const active = document.activeElement;
      const held = focusShown(active) && [top.current, bottom.current].some((b) => b?.contains(active) === true);
      if (open || held) {
        timer.current = setTimeout(later.current, PEEK_MS);
        return;
      }
      timer.current = null;
      setPeek(false);
    };
  });
  const showBars = useCallback(() => {
    if (timer.current !== null) clearTimeout(timer.current);
    setPeek(true);
    timer.current = setTimeout(() => {
      later.current();
    }, PEEK_MS);
  }, []);
  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
    },
    [],
  );
  return { peek: on && peek, showBars, barsTop: top, barsBottom: bottom };
}

/** How far the immersive view's status bar (`bar`'s holder) reaches into the stage (`area`, in a box padding the bottom
 *  safe area) while it is back (`barLift`); 0 outside the immersive view. Measured when the bar resizes (sliding is a
 *  transform, so its height holds), and again in another shell. */
function useBarLift(
  on: boolean,
  shell: string,
  bar: RefObject<HTMLElement | null>,
  area: RefObject<HTMLElement | null>,
) {
  const [lift, setLift] = useState(0);
  useLayoutEffect(() => {
    const b = bar.current;
    const box = area.current?.parentElement ?? null;
    if (!on || b === null || box === null) return;
    const measure = () => {
      setLift(barLift(b.offsetHeight, parseFloat(getComputedStyle(box).paddingBottom) || 0));
    };
    measure();
    if (typeof ResizeObserver !== "function") return;
    const watch = new ResizeObserver(measure);
    watch.observe(b);
    watch.observe(box);
    return () => {
      watch.disconnect();
    };
  }, [on, shell, bar, area]);
  return on ? lift : 0;
}

export function PhoneView({ phone }: { phone: PhoneSession }) {
  const core = useCore();
  const store = useAppStore();
  // the shell (desktop, tablet, or phone-shaped window) and how the menu stands in it
  const { shell, menu: mode } = useShellLayout();
  const docked = shell !== "phone" && mode === "dock";
  // the phone's motion: every room or size change a person makes eased in from where it stood
  const transition = useStageTransition(store);
  // the stage's area (the phone's room) and the phone's box on it
  const area = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  // each pointer holding a key (by pointerId), and the keys held as drawn
  const heldRef = useRef(new Map<number, number>());
  const [hover, setHover] = useState<number | null>(null);
  const [held, setHeldState] = useState<ReadonlySet<number>>(() => new Set());
  // one canvas for the view's life: the view is made again at each power-on (keyed by the session)
  const [canvas] = useState(makeCanvas);
  // the menu's focus between its two shapes: nothing waits when the view is first drawn
  const [focus] = useState(() => menuFocus(store.getState().menu.asked));

  useEffect(() => {
    core.attachDisplay(canvas);
  }, [core, canvas]);
  const margin = glassMargin(phone.face, phone.scale);
  const plain = !phone.options.realistic_lcd;
  const strength = lcdStrengthOf(phone.options);
  useEffect(() => {
    core.displayScale(phone.scale, margin, plain, strength);
  }, [core, phone.scale, margin, plain, strength]);
  useMonitorDpi();

  // the skin shown, through its presenter: the one the options name, else the look's default, else Generic (a picture
  // that could not be had is given up), kept while face and choice are; its views in the phone's pose (the options',
  // else the default)
  const { presenter, missing } = useMemo(
    () => shownSkin(phone.face, phone.photo ? "photo" : "drawn", phone.options.skin),
    [phone.photo, phone.face, phone.options.skin],
  );
  const pose = shownPose(phone);
  const views = useMemo(
    () => shownViews(presenter, pose, phone.options.views, phone.lostViews ?? []),
    [presenter, pose, phone.options.views, phone.lostViews],
  );
  // a skin the options name that is not offered: said once on the hint line
  const said = useRef(new Set<string>());
  useEffect(() => {
    if (missing === null || said.current.has(missing)) return;
    said.current.add(missing);
    store.getState().showNotice({ text: missing, error: false });
  }, [store, missing]);

  // the immersive view (`./immersive.ts`): the bars away, their handle at the stage's top edge
  const immersive = useImmersive();
  useFullscreenLeft();
  useEscapeLeaves(immersive);
  // a toast in the immersive view brings the bars back and stands in their band (the stage has no room the phone does
  // not fill)
  const toastShown = useToastsShown();
  // the immersive view's bars: back over the stage for a while at the handle or a tap on the ground, the corners'
  // controls rising with the status bar
  const { peek, showBars, barsTop, barsBottom } = useBarsPeek(immersive, toastShown);
  // the notices held while the phone was on the whole screen, let go with the view
  useEffect(
    () => () => {
      seeHeldNotices(true);
    },
    [],
  );
  const { unseen } = useHeldNotices();
  useEffect(() => {
    if (immersive && toastShown) showBars();
  }, [immersive, toastShown, showBars]);
  // how the bars stand: one rule for every bar (`../../shared/layout/shell.ts`)
  const collapsed = useApp((s) => s.barCollapsed);
  const bars = barsOf(shell, { immersive, peek, collapsed });
  const lift = useBarLift(immersive, shell, barsBottom, area);

  const focusStage = useCallback(() => {
    box.current?.focus({ preventScroll: true });
  }, []);
  // a finger's touch areas (`../../model/skin/touch.ts`): the scene shown and the reach at the stage's density, read at
  // the finger's down
  const touchAt = useRef<{ scene: Scene; reach: Reach } | null>(null);
  const onTouchAt = useCallback((at: { scene: Scene; reach: Reach }) => {
    touchAt.current = at;
  }, []);
  // an iPhone's tick comes with the tap's click as the finger lifts (`./stage/TapArea.tsx`)
  const tapTick = useApp((s) => s.feel.tick === "tap");
  const { kinds, names } = phone.face;
  const phoneUi = useMemo<PhoneUi>(
    () => ({
      canvas,
      focusStage,
      hover: setHover,
      held,
      holding: (pointer) => heldRef.current.get(pointer) ?? null,
      pointers: () => heldRef.current,
      setHeld: (pointer, k) => {
        if (k === null) heldRef.current.delete(pointer);
        else heldRef.current.set(pointer, k);
        setHeldState(new Set(heldRef.current.values()));
      },
      keyAt: (x, y, contact, target) => {
        const at = touchAt.current;
        const own = box.current;
        const b = own?.getBoundingClientRect();
        // the box as shown (scaled while a size change eases in), its scale taken off
        const by = own && b && own.offsetWidth > 0 ? b.width / own.offsetWidth : 1;
        const hit = at && b ? touchHit(at.scene, (x - b.left) / by, (y - b.top) / by, at.reach, contact / by) : null;
        if (hit !== null) return "key" in hit && hit.device === PHONE ? hit.key : null;
        const el = target instanceof Element ? target.closest("[data-phone-keys] [data-key]") : null;
        const k = el ? names.indexOf(el.getAttribute("data-key") ?? "") : -1;
        return k >= 0 ? k : null;
      },
      plug: (k) => kinds[k] === "plug",
      tick: () => {
        store.getState().tick();
      },
      lift: tapTick,
    }),
    [canvas, focusStage, held, kinds, names, store, tapTick],
  );
  // a finger on the phone is its box's (`./PhoneUi.tsx`'s `stageTouch`)
  const fingers = useStageTouch(core, phoneUi);
  // where the menu stands, for what opens it (a command, a meter, the handle): its panel while docked, else its sheet;
  // set before the frame is drawn
  useLayoutEffect(() => {
    store.getState().setMenuAt(docked ? "panel" : "sheet");
  }, [store, docked]);
  // the bands the bars keep for toasts (`./stage/toastBands.ts`)
  const [bands] = useState(makeBands);

  const stage = (
    <StageArea
      core={core}
      phone={phone}
      presenter={presenter}
      views={views}
      phoneUi={phoneUi}
      fingers={fingers}
      transition={transition}
      area={area}
      box={box}
      onTouchAt={onTouchAt}
      immersive={{ on: immersive, peek, away: bars.away, show: showBars, unseen, lift }}
    />
  );
  const Shell = shell === "phone" ? PhoneShell : shell === "tablet" ? TabletShell : DesktopShell;
  return (
    <BandsContext value={bands}>
      <PhoneUiContext value={phoneUi}>
        {/* as tall as the app (`#root`: `--app-h`), in the page's flow, never a fixed viewport-tall box (iOS's
            home-screen app leaves a band under one: `../../shared/layout/appHeight.ts`); the stage's ground reaching
            the window's edges under the safe areas */}
        <div className="h-full bg-stage">
          <Shell
            phone={phone}
            stage={stage}
            overlays={<Overlays focusStage={focusStage} />}
            focus={focus}
            focusStage={focusStage}
            hover={hover}
            bars={bars}
            immersive={immersive ? (peek ? "peek" : "on") : undefined}
            barsTop={barsTop}
            barsBottom={barsBottom}
          />
        </div>
      </PhoneUiContext>
    </BandsContext>
  );
}
