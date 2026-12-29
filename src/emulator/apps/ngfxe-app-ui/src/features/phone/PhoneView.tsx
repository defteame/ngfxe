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
import { askFrame, laidBoxOf, UPRIGHT } from "@ngfxe/ui-kit/frame";
import { fieldHasKeyboard, onOverlays, openOverlays, overlayOpen, type OpenOverlay } from "@ngfxe/ui-kit/overlay";

import { lcdStrengthOf } from "../../model/options/lcdStrength";
import { glassMargin } from "../../model/skin/layout";
import { navDown } from "../../model/skin/nav";
import { PHONE, type Scene } from "../../model/skin/scene";
import { shownSkin } from "../../model/skin/shown";
import { touchHit, type Reach } from "../../model/skin/touch";
import { shownPose, shownViews } from "../../model/skin/views";
import { barsOf } from "../../shared/layout/shell";
import { useShellLayout } from "../../shared/layout/ShellProvider";
import { useApp, useAppStore, useCore } from "../../store/context";
import { Pen, penAt } from "../../model/input/pen";
import { doneWith } from "../../model/input/pointerFocus";
import type { Rock } from "../../model/input/rock";
import type { AppState } from "../../store/state";
import type { PhoneSession } from "../../store/store";
import { windowComing } from "../chrome";
import { StopAsk } from "../home";
import { KeymapEditor } from "../keymap";
import { AboutDialog } from "./dialogs/AboutDialog";
import { CallDialog } from "./dialogs/CallDialog";
import { MailDialog } from "./dialogs/MailDialog";
import { MailSentDialog } from "./dialogs/MailSentDialog";
import { MmsDialog } from "./dialogs/MmsDialog";
import { MmsSentDialog } from "./dialogs/MmsSentDialog";
import { OtaDialog } from "./dialogs/OtaDialog";
import { SmsDialog } from "./dialogs/SmsDialog";
import { SoundsDialog } from "./dialogs/SoundsDialog";
import { WaveDialog } from "./dialogs/WaveDialog";
import styles from "./face/Face.module.css";
import { barLift, PEEK_MS, useEscapeLeaves, useFullscreenLeft, useImmersive, useLying } from "./immersive";
import { focusBack as backFrom } from "./focusBack";
import { menuFocus } from "./menu/menuFocus";
import { Loupe } from "./Loupe";
import { Failure } from "./panels/Failure";
import { EarlierRunAsk } from "./panels/EarlierRunAsk";
import { OldSnapshotDialog } from "./panels/OldSnapshotDialog";
import { PhoneUiContext, useStageTouch, type PhoneActs, type PhoneUi } from "./PhoneUi";
import { CloseUp } from "./closeup/CloseUp";
import { usePageTurn } from "./closeup/usePageTurn";
import { useF6, useNoSwipeBack, useWheelKeys } from "./closeup/usePageHands";
import { useCloseUp } from "./closeup/useCloseUp";
import { DesktopShell } from "./shell/DesktopShell";
import { PhoneShell } from "./shell/PhoneShell";
import { TabletShell } from "./shell/TabletShell";
import { useCalm } from "./shell/useCalm";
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

/** Whether a window stands over the phone's page. */
const windowed = (s: AppState): boolean => s.dialog !== null || s.oldSnapshot !== null || s.earlierRun !== null;

/** The dialogs: each follows its own part of the state, not every status report. */
const Overlays = memo(function Overlays({ focusBack }: { focusBack: () => void }) {
  return (
    <>
      <SmsDialog />
      <MmsDialog />
      <MmsSentDialog />
      <MailDialog />
      <MailSentDialog />
      <OtaDialog />
      <CallDialog />
      <AboutDialog />
      <SoundsDialog />
      <WaveDialog />
      <KeymapEditor onCloseFocus={focusBack} />
      <OldSnapshotDialog focusBack={focusBack} />
      <EarlierRunAsk focusBack={focusBack} />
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
 *  open, a toast shows (`toastShown`) or a bar has keyboard focus, or until `hideBars`. */
function useBarsPeek(on: boolean, toastShown: boolean) {
  const [peek, setPeek] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const later = useRef<() => void>(() => undefined);
  useEffect(() => {
    later.current = () => {
      const open = overlayOpen() || toastShown;
      const active = document.activeElement;
      // whichever edge the bar stands along
      const held = focusShown(active) && active?.closest("[data-bars]") !== null;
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
  const hideBars = useCallback(() => {
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = null;
    setPeek(false);
  }, []);
  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
    },
    [],
  );
  return { peek: on && peek, showBars, hideBars };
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

/** How long a tap's key shows down, milliseconds: long enough to see, over before a finger comes down again. */
const FLASH_MS = 120;

/** The keys shown down for a moment, and how to show one. */
function useFlash() {
  const [flashed, setFlashed] = useState<ReadonlySet<number>>(() => new Set());
  const timers = useRef(new Map<number, ReturnType<typeof setTimeout>>());
  const flash = useCallback((key: number) => {
    const on = timers.current;
    const show = () => {
      setFlashed(new Set(on.keys()));
    };
    clearTimeout(on.get(key));
    on.set(
      key,
      setTimeout(() => {
        on.delete(key);
        show();
      }, FLASH_MS),
    );
    show();
  }, []);
  useEffect(() => {
    const on = timers.current;
    return () => {
      for (const t of on.values()) clearTimeout(t);
      on.clear();
    };
  }, []);
  return { flashed, flash };
}

export function PhoneView({ phone }: { phone: PhoneSession }) {
  const core = useCore();
  const store = useAppStore();
  // the shell (desktop, tablet, or phone-shaped window) and how the menu stands in it
  const { shell, menu: mode } = useShellLayout();
  const docked = shell !== "phone" && mode === "dock";
  const calm = useCalm(shownPose(phone));
  // the phone's motion: every room or size change a person makes eased in from where it stood
  const transition = useStageTransition(store);
  // the stage's area (the phone's room) and the phone's box on it
  const area = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  // each pointer holding a key (by pointerId), and the keys held as drawn
  const heldRef = useRef(new Map<number, number>());
  const [hover, setHover] = useState<number | null>(null);
  const [held, setHeldState] = useState<ReadonlySet<number>>(() => new Set());
  const [pressedAt, setPressedAt] = useState<ReadonlyMap<number, string>>(() => new Map());
  // the pointers rocking the navigation key, and the keys a tap shows down for a moment
  const [rocks] = useState(() => new Map<number, Rock>());
  // the pen on a display that takes touch
  const [pen] = useState(
    () =>
      new Pen(({ display, x, y }, down) => {
        core.command({ cmd: "touch", display, x, y, down });
      }),
  );
  const [rocked, setRockedState] = useState<ReadonlySet<number>>(() => new Set());
  const [awaited, setAwaited] = useState<number | null>(null);
  const { flashed, flash } = useFlash();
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

  // held on its side in this pose: it lies so on a phone's screen that stands, unless it is to be upright, and has all
  // of one that lies with it
  const sideways = phone.face.poses[pose]?.hold === "right";
  useLying(sideways);
  // the immersive view (`./immersive.ts`): the bars away, their handle at the stage's top edge
  const immersive = useImmersive();
  useFullscreenLeft();
  useEscapeLeaves(immersive);
  // a toast in the immersive view brings the bars back and stands in their band (the stage has no room the phone does
  // not fill)
  const toastShown = useToastsShown();
  // the immersive view's bars: back over the stage for a while at the handle or a tap on the ground, the corners'
  // controls rising with the status bar
  const { peek, showBars, hideBars } = useBarsPeek(immersive, toastShown);
  const barsTop = useRef<HTMLDivElement>(null);
  const barsBottom = useRef<HTMLDivElement>(null);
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
  // as the click ends, before any key: the click's last listener, and behind what the control's own work draws (also
  // for a click sent by a script). Where that work opened a window or moved the keyboard, it stays there, and at the
  // control where the window it asked for is still loading
  useEffect(() => {
    const clicked = (e: MouseEvent) => {
      const control = doneWith(e);
      if (control === null) return;
      queueMicrotask(() => {
        if (document.activeElement === control && !windowComing()) focusStage();
      });
    };
    window.addEventListener("click", clicked);
    return () => {
      window.removeEventListener("click", clicked);
    };
  }, [focusStage]);
  const staged = useRef(false);
  const stageCame = useCallback(() => {
    const at = document.activeElement;
    if (!staged.current || at === null || at === document.body) focusStage();
    staged.current = true;
  }, [focusStage]);
  // what had the keyboard as a window opened
  const opener = useRef<Element | null>(null);
  useEffect(
    () =>
      store.subscribe((s, was) => {
        if (windowed(s) && !windowed(was)) opener.current = document.activeElement;
      }),
    [store],
  );
  const focusBack = useCallback(() => {
    backFrom(opener.current);
  }, []);
  // a finger's touch areas (`../../model/skin/touch.ts`): the scene shown and the reach at the stage's density, read at
  // the finger's down
  const touchAt = useRef<{ scene: Scene; reach: Reach } | null>(null);
  const onTouchAt = useCallback((at: { scene: Scene; reach: Reach }) => {
    touchAt.current = at;
  }, []);
  // an iPhone's tick comes with the tap's click as the finger lifts (`./stage/TapArea.tsx`)
  const tapTick = useApp((s) => s.feel.tick === "tap");
  const { key } = phone;
  const { displays, kinds, names, nav, places } = phone.face;
  const down = useMemo(() => (flashed.size === 0 ? held : new Set([...held, ...flashed])), [held, flashed]);
  const { close, facts, hands, upright } = useCloseUp(core, phone, immersive);
  const computer = facts !== null && shell !== "phone";
  const acts = useMemo<PhoneActs>(() => {
    /** A page point in the scene shown, the box as shown (scaled while a size change eases in), its scale taken off. */
    const inScene = (x: number, y: number) => {
      const at = touchAt.current;
      const own = box.current;
      if (!at || !own) return null;
      const b = laidBoxOf(own);
      const by = own.offsetWidth > 0 ? b.width / own.offsetWidth : 1;
      return { ...at, x: (x - b.left) / by, y: (y - b.top) / by, by };
    };
    /** The key whose element a pointer's target is in, or null. */
    const keyOf = (target: EventTarget | null | undefined) => {
      const el = target instanceof Element ? target.closest("[data-phone-keys] [data-key]") : null;
      const k = el ? names.indexOf(el.getAttribute("data-key") ?? "") : -1;
      return k >= 0 ? k : null;
    };
    const keyAt: PhoneUi["keyAt"] = (x, y, contact, target) => {
      const at = inScene(x, y);
      const hit = at && touchHit(at.scene, at.x, at.y, at.reach, contact / at.by);
      if (hit) return "key" in hit && hit.device === PHONE ? hit.key : null;
      return keyOf(target);
    };
    return {
      canvas,
      hands,
      focusStage,
      stageCame,
      focusBack,
      hideBars,
      hover: setHover,
      holding: (pointer) => heldRef.current.get(pointer) ?? null,
      pointers: () => heldRef.current,
      setHeld: (pointer, k, place) => {
        if (k === null) heldRef.current.delete(pointer);
        else {
          heldRef.current.set(pointer, k);
          setPressedAt((was) => {
            if (was.get(k) === place) return was;
            const now = new Map(was);
            if (place === undefined) now.delete(k);
            else now.set(k, place);
            return now;
          });
        }
        setHeldState(new Set(heldRef.current.values()));
      },
      keyAt,
      navAt: (x, y, contact, target) => {
        const at = store.getState().navSlide ? inScene(x, y) : null;
        if (!at) return null;
        const key = contact === null ? keyOf(target) : keyAt(x, y, contact, target);
        return navDown({ names, nav, places }, at.scene, at.x, at.y, key, contact !== null);
      },
      penAt: (x, y, on) => {
        const at = inScene(x, y);
        return at && penAt(at.scene, displays, at.x, at.y, on);
      },
      pen,
      aims: () => store.getState().precisePens.has(key),
      rocks,
      setRocked: (keys) => {
        setRockedState(new Set(keys));
      },
      setAwaited,
      flash,
      plug: (k) => kinds[k] === "plug",
      tick: () => {
        store.getState().tick();
      },
      lift: tapTick,
    };
  }, [
    canvas,
    displays,
    focusStage,
    stageCame,
    focusBack,
    hideBars,
    flash,
    hands,
    key,
    kinds,
    names,
    nav,
    pen,
    places,
    rocks,
    store,
    tapTick,
  ]);
  const phoneUi = useMemo<PhoneUi>(
    () => ({ ...acts, acts, held: down, rocked, awaited, pressedAt }),
    [acts, down, rocked, awaited, pressedAt],
  );
  useEffect(() => {
    // the computer's keyboard presses a key at no place of the page
    const typed = () => {
      setPressedAt((was) => {
        const now = new Map([...was].filter(([k]) => [...heldRef.current.values()].includes(k)));
        return now.size === was.size ? was : now;
      });
    };
    window.addEventListener("keydown", typed, true);
    return () => {
      window.removeEventListener("keydown", typed, true);
    };
  }, []);
  useWheelKeys(area, box, computer ? facts : null, hands);
  useF6(facts !== null && facts.cells.length > 0, box, immersive ? showBars : null, focusStage);
  // a finger on the phone, and the mouse on its navigation key, is its box's (`./PhoneUi.tsx`'s `stageTouch`)
  const fingers = useStageTouch(hands, acts);
  useNoSwipeBack(sideways && shell === "phone");
  usePageTurn();
  useLayoutEffect(() => {
    askFrame({ hold: sideways ? "right" : "upright", upright });
    // the form whose field turned the page upright: it stays so until the form is gone, whatever has the focus in it, or
    // the first tap on its button would only turn the page back
    let form: OpenOverlay | null = null;
    const typing = () => {
      const at = document.activeElement;
      const open = openOverlays();
      // a list opens no keyboard
      const field = fieldHasKeyboard() && at?.tagName !== "SELECT";
      if (field) form = open.find((o) => o.el.contains(at)) ?? null;
      else if (form !== null && !open.includes(form)) form = null;
      askFrame({ typing: field || form !== null });
    };
    document.addEventListener("focusin", typing);
    document.addEventListener("focusout", typing);
    const heard = onOverlays(typing);
    return () => {
      heard();
      document.removeEventListener("focusin", typing);
      document.removeEventListener("focusout", typing);
    };
  }, [sideways, upright]);
  useLayoutEffect(
    () => () => {
      askFrame(UPRIGHT);
    },
    [],
  );
  // where the menu stands, for what opens it (a command, a meter, the handle): its panel while docked, else its sheet;
  // set before the frame is drawn
  useLayoutEffect(() => {
    store.getState().setMenuAt(docked ? "panel" : "sheet");
  }, [store, docked]);
  // the bands the bars keep for toasts (`./stage/toastBands.ts`)
  const [bands] = useState(makeBands);

  const stageImmersive = { on: immersive, peek, away: bars.away, show: showBars, unseen, lift };
  const stage =
    close !== null ? (
      <CloseUp
        hands={close.hands}
        latched={close.latched}
        caps={close.caps}
        phone={phone}
        presenter={presenter}
        facts={close.facts}
        choice={close.choice}
        own={close.own}
        fingers={fingers}
        area={area}
        box={box}
        onTouchAt={onTouchAt}
        immersive={stageImmersive}
      />
    ) : (
      <>
        <StageArea
          facts={facts}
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
          immersive={stageImmersive}
        />
      </>
    );
  const Shell = shell === "phone" ? PhoneShell : shell === "tablet" ? TabletShell : DesktopShell;
  return (
    <BandsContext value={bands}>
      <PhoneUiContext value={phoneUi}>
        {/* as tall as the app (`#root`: `--app-h`), in the page's flow, never a fixed viewport-tall box (iOS's
            home-screen app leaves a band under one: `@ngfxe/ui-kit/frame`); the stage's ground reaching
            the window's edges under the safe areas */}
        <div
          className="relative h-full bg-stage"
          data-calm={calm ? "" : undefined}
          onMouseDownCapture={(e) => {
            // a press that the phone does not take leaves the keyboard where it is
            if (calm && !(e.target as Element).closest("button, a, input")) e.preventDefault();
          }}
        >
          <Shell
            phone={phone}
            stage={stage}
            overlays={
              <>
                <Overlays focusBack={focusBack} />
                <Loupe displays={displays} />
              </>
            }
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
