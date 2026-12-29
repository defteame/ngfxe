// SPDX-License-Identifier: MPL-2.0
// The running phone's stage (`../PhoneView.tsx` draws it in its shell): its room, the phone in it and what floats on
// it.
// - Its room is the stage's own box as the shell lays it out (`../../../shared/layout/room.ts`): what the bars, the
//   menu and the safe areas leave, never the visual viewport's.
// - Its size (`../../../model/skin/size.ts`): "as large as fits" the shown views by the phone itself (bodies, keys and
//   screens; a picture's ground is cut at the stage's edges, nothing scrolls), with no key or screen under what floats,
//   in the first float shape that leaves them clear. The measure goes to the store at once, but while the window is
//   dragged a larger scale only once it is still (`useMeasured`). A size larger than the stage scrolls it; a person's
//   change eases in (`./StageTransition.ts`); a pinch and Ctrl with the wheel step it (`./SizeControl.tsx`).
// - What stands beside the phone, never over its keys or screens nor over each other: the restart card and the install
//   queue while open; in a column at the stage's right (the card at its top, the queue at its foot, above a sideways
//   phone's status and controls), or on an upright phone's window in a band at the stage's top (the card) and one at
//   its foot (the queue, rising with the status bar while the immersive view's bars are back). The phone is laid out in
//   the room they leave, and they come, once nobody has pressed its keys for a second (`./docks.ts`).
// - The camera's, the microphone's and the compass's asks come while the phone's keys are pressed, so the phone never
//   moves for them: one at a time, under the restart card, in what is free at the phone's right, else over the stage's
//   top (an upright phone's window), over no key but the power key.
// - What floats on it: on a sideways phone's window, the phone's status over its controls (the same box shown or
//   hidden, so the phone never moves); upright with the bar hidden, the bar's tab over the stage's foot
//   there; in the immersive view the bars' handle at the top edge (middle, or the left corner where the middle is over
//   a key); once, the privacy card beside the phone, else above the stage.
// - Toasts keep clear of every key and screen shown (the kit's lane): along the stage's top on a larger window, just
//   above the bar on a phone's, or in a band a bar reserves (`./toastBands.ts`) where nothing else is clear.
//
// A finger on the phone presses its keys: the box takes every touch (no pan, zoom or double tap) unless the phone is
// larger than the stage; a tap on the ground in the immersive view brings the bars back.

import {
  Suspense,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type RefObject,
} from "react";

import { ChevronUpIcon } from "lucide-react";

import { interactive } from "@ngfxe/ui-kit/components/interactive";
import { useToastRoom, type ToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { Tip } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { boxOf, pointOf } from "@ngfxe/ui-kit/frame";

import type { Core } from "../../../core/types";
import type { CloseUpFacts } from "../../../model/skin/closeUp";
import { shownPose, shownViews } from "../../../model/skin/views";
import type { Presenter } from "../../../model/skin/presenter";
import {
  allClear,
  betweenFit,
  type FitRoom,
  type PosesFit,
  fitScale,
  floatingSets,
  floatingShape,
  keysClear,
  overhang,
  posesFit,
  standsIn,
  type Scene,
} from "../../../model/skin/scene";
import { routeFor } from "../../../model/input/keyRoute";
import { realWithin, shownBetween, type Measure } from "../../../model/skin/size";
import { reachOf, type Reach } from "../../../model/skin/touch";
import { midDrag, type Room, type RoomChange, SETTLE_MS, useStageRoom } from "../../../shared/layout/room";
import {
  boxSize,
  chromeInset,
  type FloatSize,
  keepAtLeast,
  SIDEWAYS_CLEAR,
  toastLaneSizes,
  useFloatProfile,
  useFloaters,
  useMeasureFloater,
  useStageKeep,
} from "../../../shared/layout/occluders";
import { useShellLayout } from "../../../shared/layout/ShellProvider";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { chunk } from "../../chrome";
import { PhonePrivacyCard } from "../../privacy";
import styles from "../face/Face.module.css";
import { MediaAccessDialog } from "../dialogs/MediaAccessDialog";
import { MediaAskBar } from "../panels/MediaAskBar";
import { RestartBar } from "../panels/RestartBar";
import type { PhoneUi, useStageTouch } from "../PhoneUi";
import { stageControls } from "../registry/stage";
import { UntouchedWhole } from "../closeup/UntouchedWhole";
import { WholeWords } from "../closeup/WholeWords";
import { useDrawnCorner } from "../face/corner";
import { useBarStowed } from "../shell/BarToggle";
import { HeldBadge } from "../shell/HeldBadge";
import { CardOff, cardOffScreens, useCardOff } from "./CardOff";
import { asksSpan, sameDocks, useWhenQuiet } from "./docks";
import { EmptyBattery } from "./EmptyBattery";
import { StorageNote, useStorageSilent } from "./StorageNote";
import { SceneView } from "./SceneView";
import { useDensity, useRealStep, useSizeGestures } from "./SizeControl";
import type { StageTransition } from "./StageTransition";
import { seenScreen } from "./stageGeometry";
import { stageHitAt } from "./stageHit";
import { TapArea } from "./TapArea";
import { OffNote } from "./OffNote";
import { BandsContext, bandOf, useBandsVersion } from "./toastBands";
import { TouchAreas, touchAreasAsked } from "./TouchAreas";

/** The install card, a script of its own: most visits never open it. */
const card = () => import("../panels/InstallPanel").then((m) => m.InstallPanel);
const InstallColumn = chunk(() => card().then((Card) => () => <Card />));
const InstallBand = chunk(() => card().then((Card) => () => <Card at="band" />));
const InstallLow = chunk(() => card().then((Card) => () => <Card at="low" />));

/** The width of the widest of some elements. */
function widest(all: readonly Element[]): number {
  return Math.max(0, ...all.map((c) => (c as HTMLElement).offsetWidth));
}

/** A sideways phone's status over its controls as it stands in the corner: as wide as the widest, as tall as the column
 *  (its own box is the stage's width). */
function asideSize(e: HTMLElement): FloatSize {
  return { w: widest([...e.children]), h: e.offsetHeight };
}

/** The controls alone: the column's last. */
function controlsSize(e: HTMLElement): FloatSize {
  const last = e.lastElementChild;
  return last instanceof HTMLElement ? boxSize(last) : { w: 0, h: 0 };
}

/** What stands over the controls: from the column's top to the foot of the last of it. */
function statusSize(e: HTMLElement): FloatSize {
  const over = [...e.children].slice(0, -1) as HTMLElement[];
  const last = over.at(-1);
  return { w: widest(over), h: last === undefined ? 0 : last.offsetTop + last.offsetHeight };
}

/** The corner controls' motion (`translate`): the panels' timing. */
const RISE = "transition-[translate] duration-(--dur-panel) ease-(--ease-out)";

/** A band's inset from the stage's edges on a phone's window: the toasts' own. */
const BAND_INSET = 8;

/** The install queue's column at the stage's right: 40 % of the stage, 280 to 380 px. */
function queueColumn(width: number): number {
  return Math.round(Math.min(380, Math.max(280, width * 0.4)));
}

/** An element's height as drawn while `on` (0 while off), kept current as it changes; `key` names the element drawn
 *  where the ref may hold another. */
function useDrawnHeight(el: RefObject<HTMLElement | null>, on: boolean, key: unknown = null): number {
  const [h, setH] = useState(0);
  useLayoutEffect(() => {
    const e = el.current;
    if (!on || e === null) return;
    const update = () => {
      setH(e.offsetHeight);
    };
    update();
    // what it holds coming and going, and its size changing
    const held = new MutationObserver(update);
    held.observe(e, { childList: true, subtree: true });
    const watch = typeof ResizeObserver === "function" ? new ResizeObserver(update) : null;
    watch?.observe(e);
    return () => {
      held.disconnect();
      watch?.disconnect();
    };
  }, [el, on, key]);
  return on ? h : 0;
}

/** The view's measure of the stage, given to the store (`../../../model/skin/size.ts`): the scale that fits `room`, the
 *  real size's step, whether the stage stands tall, a communicator's pose, before the frame is drawn (so the phone's
 *  first frame is at its size); but while the window is dragged (`midDrag`), a larger scale only once the room has held for SETTLE_MS. */
function useMeasured(m: Measure, room: Room, place: (m: Measure, grow: boolean) => void): void {
  // when the phone was shown, and the room's last two changes
  const shownAt = useRef<number | null>(null);
  const changes = useRef<{ before: RoomChange | null; now: RoomChange | null }>({ before: null, now: null });
  useLayoutEffect(() => {
    const at = performance.now();
    shownAt.current ??= at;
    changes.current = { before: changes.current.now, now: { room, at } };
  }, [room]);
  const { fit, between, real, tall, pose } = m;
  useLayoutEffect(() => {
    const measure = {
      fit,
      ...(between === undefined ? {} : { between }),
      real,
      tall,
      ...(pose === undefined ? {} : { pose }),
    };
    const { before, now } = changes.current;
    const dragging = now !== null && midDrag(before, now, shownAt.current ?? now.at);
    place(measure, !dragging);
    if (!dragging) return;
    const t = setTimeout(() => {
      place(measure, true);
    }, SETTLE_MS);
    return () => {
      clearTimeout(t);
    };
  }, [fit, between, real, tall, pose, place]);
}

/** A size larger than the stage: the scroller (`area`) scrolled so the phone's display (in `box`) stands in its middle;
 *  a size within it is centred by layout. */
function centreDisplay(area: HTMLElement | null, box: HTMLElement | null): void {
  const scroller = area?.querySelector<HTMLElement>("[data-phone-scroll]");
  const lcd = boxOf(seenScreen(box));
  if (!scroller || !lcd) return;
  if (scroller.scrollWidth <= scroller.clientWidth && scroller.scrollHeight <= scroller.clientHeight) return;
  const s = boxOf(scroller);
  scroller.scrollLeft += lcd.left + lcd.width / 2 - (s.left + scroller.clientWidth / 2);
  scroller.scrollTop += lcd.top + lcd.height / 2 - (s.top + scroller.clientHeight / 2);
}

/** Marks `at` (the phone's stage) with `data-typing` while a key would go to the phone: the page has the keyboard, and
 *  its focus is where `routeFor` sends keys to the phone. Written on the element as the focus moves, no render. */
export function useTyping(at: { current: HTMLElement | null }): void {
  useEffect(() => {
    const el = at.current;
    if (!el) return;
    const mark = () => {
      const has = typeof document.hasFocus !== "function" || document.hasFocus();
      el.toggleAttribute("data-typing", has && routeFor(document.activeElement) === "phone");
    };
    // a focus moving between elements: asked once both events have happened
    let queued = false;
    const later = () => {
      if (queued) return;
      queued = true;
      queueMicrotask(() => {
        queued = false;
        mark();
      });
    };
    mark();
    document.addEventListener("focusin", later);
    document.addEventListener("focusout", later);
    window.addEventListener("focus", later);
    window.addEventListener("blur", later);
    return () => {
      document.removeEventListener("focusin", later);
      document.removeEventListener("focusout", later);
      window.removeEventListener("focus", later);
      window.removeEventListener("blur", later);
    };
  }, [at]);
}

/** The immersive view as the stage has it: on, its bars back for a while (`peek`) or away (`away`), how to bring them
 *  back (`show`), the notices held meanwhile (`unseen`), and how far the status bar reaches in while back (`lift`). */
export interface StageImmersive {
  on: boolean;
  peek: boolean;
  away: boolean;
  show: () => void;
  unseen: number;
  lift: number;
}

/** The running phone's stage: `phone` through its skin's `presenter`, the `views` shown side by side; `area` its room,
 *  `box` the phone's box, `onTouchAt` told the scene and reach a finger's touch is read at; `fingers` the stage's
 *  touch; `transition` the phone's motion. */
export function StageArea({
  core,
  phone,
  presenter,
  views,
  phoneUi,
  fingers,
  transition,
  area,
  box,
  onTouchAt,
  immersive,
  railed = false,
  facts = null,
}: {
  core: Core;
  phone: PhoneSession;
  presenter: Presenter;
  views: readonly string[];
  phoneUi: PhoneUi;
  fingers: ReturnType<typeof useStageTouch>;
  transition: StageTransition;
  area: RefObject<HTMLDivElement | null>;
  box: RefObject<HTMLDivElement | null>;
  onTouchAt: (at: { scene: Scene; reach: Reach }) => void;
  immersive: StageImmersive;
  /** The view's controls stand beside the stage (`../closeup/Rail.tsx`), not on it. */
  railed?: boolean;
  /** A phone held sideways before a wide display. */
  facts?: CloseUpFacts | null;
}) {
  const store = useAppStore();
  const panelOpen = useApp((s) => s.menu.panelOpen);
  // off for a change of its memory card: what is being done (`./CardOff.tsx`), said over the phone unless the menu's
  // sheet lies over it
  const cardOff = useCardOff();
  // starting, while the browser's storage answers nothing: said in the same place, before anything of its card
  const silent = useStorageSilent();
  const sheetOver = useApp((s) => s.menu.at === "sheet" && s.menu.sheetOpen);
  const { shell, menu: mode, turned } = useShellLayout();
  const phoneShell = shell === "phone";
  const docked = !phoneShell && mode === "dock";
  const stowed = useBarStowed();
  useLayoutEffect(() => {
    transition.dock(docked);
    transition.line(phoneShell && !turned && !immersive.on);
  });
  // the stage's area: its box, less what stands beside the phone, is the phone's room, a person's change of it eased
  // in
  const whole = useStageRoom(panelOpen, area, transition.roomWillChange, stowed);
  // beside the phone, never over it nor over each other: the restart card, and the install queue while open; on an
  // upright phone's window in a band at the stage's top and one at its foot, else in a column at its right (the card at
  // its top, the queue at its foot, above a sideways phone's status and controls), each as tall as drawn
  const queueOpen = useApp((s) => s.content.open);
  const band = phoneShell && !turned;
  const profile = useFloatProfile();
  const floaters = useFloaters(profile);
  const inset = chromeInset();
  const cards = useRef<HTMLDivElement>(null);
  const asksAt = useRef<HTMLDivElement>(null);
  const queueBand = useRef<HTMLDivElement>(null);
  const cardsH = useDrawnHeight(cards, true, band);
  const asksH = useDrawnHeight(asksAt, true, band);
  const queueH = useDrawnHeight(queueBand, queueOpen && band);
  // a sideways phone's status and controls in the stage's bottom right corner: the column stands above them, as wide
  // as they are at least
  const asideShown = phoneShell && turned && !immersive.away && !railed;
  const asideAt = asideShown ? floaters.aside : null;
  const column = Math.max(queueColumn(whole.width), asideAt?.w ?? 0);
  const docks = useWhenQuiet(
    area,
    {
      top: band && cardsH > 0 ? cardsH + 2 * BAND_INSET : 0,
      right: !band && (queueOpen || cardsH > 0) ? column + inset : 0,
      bottom: band && queueH > 0 ? queueH + 2 * BAND_INSET : 0,
    },
    sameDocks,
  );
  // what has no room yet is not seen: it would lie over the phone
  const cardsWait = cardsH > 0 && (band ? docks.top : docks.right) === 0 && "invisible";
  const queueWaits = queueOpen && (band ? docks.bottom : docks.right) === 0 && "invisible";
  const room = useMemo(
    () => ({
      ...whole,
      width: Math.max(0, whole.width - docks.right),
      height: Math.max(0, whole.height - docks.top - docks.bottom),
    }),
    [whole, docks.top, docks.right, docks.bottom],
  );
  const pose = shownPose(phone);
  // the drawn phone's corners, the theme's: laid out again when the theme changes them
  const drawnCorner = useDrawnCorner();
  const layAt = useCallback(
    (scale: number, dpr: number) => presenter.layout({ pose, views, scale, dpr, corner: drawnCorner }),
    [presenter, pose, views, drawnCorner],
  );
  const sceneAt = useCallback((scale: number) => layAt(scale, room.dpr), [layAt, room.dpr]);
  const lift = immersive.lift;
  // the room "as large as fits" reads: the drawn phone keeps clear of the bars and the menu (its lights and glow reach
  // past its body); a picture keeps its crisp size
  const beside = useStageKeep(immersive.on);
  const drawn = presenter.kind === "generic";
  // held sideways in this position, its display across the stage: clear of the stage's edges, and at Fit between two
  // crisp scales where that is larger (`betweenFit`)
  const sideways = presenter.face.poses[pose]?.hold === "right";
  const fitRoom = useMemo(() => {
    if (sideways) return { ...room, keep: keepAtLeast(beside, SIDEWAYS_CLEAR) };
    return drawn ? { ...room, keep: beside } : room;
  }, [room, beside, drawn, sideways]);
  // what floats on the stage, in its possible shapes, the first leaving every key and screen clear: nothing (the
  // controls are the bars'), except on a sideways phone's window the status over its controls (away in the immersive
  // view), on an upright one the toasts' lane above the bar or along the top; the immersive view's handle at the
  // top's middle or left corner; each as measured where drawn (`../../../shared/layout/occluders.ts`)
  const corners = useMemo(
    () =>
      floatingSets(room, {
        phone: phoneShell,
        turned,
        immersive: immersive.on,
        stowed,
        inset,
        // the status and controls under the column stand beside the phone, not over it; they are one box, but for a
        // phone held sideways, which reaches in beside the narrower
        sizes: {
          ...floaters,
          ...(sideways && !railed ? {} : { status: null, controls: null }),
          ...(docks.right > 0 || railed ? { aside: null } : {}),
          lane: toastLaneSizes(),
        },
      }),
    [room, floaters, inset, immersive.on, phoneShell, turned, sideways, stowed, docks.right, railed],
  );
  // as large as every pose fits (each with its ticked views), so a phone keeps one size as it opens and closes; the
  // tallest pose decides, laid out below the least scale where even that overflows (`posesFit`), so at Fit the stage
  // never scrolls; a communicator is as large as the pose shown fits
  const alone = presenter.face.form === "communicator";
  const otherPoses = useMemo(
    () =>
      presenter.face.poses
        .map((_, p) => p)
        .filter((p) => p !== pose && !alone)
        .map((p) => ({ p, views: shownViews(presenter, p, phone.options.views, phone.lostViews ?? []) })),
    [presenter, pose, alone, phone.options.views, phone.lostViews],
  );
  const posed = useMemo(
    () =>
      posesFit(
        fitRoom,
        [{ p: pose, views }, ...otherPoses].map(
          (o) => (scale: number, dpr: number) =>
            presenter.layout({ pose: o.p, views: o.views, scale, dpr, corner: drawnCorner }),
        ),
        corners,
      ),
    [fitRoom, pose, views, otherPoses, presenter, drawnCorner, corners],
  );
  const fit = posed.scale;
  const betweenOf = useCallback(
    (at: FitRoom, crisp: PosesFit): PosesFit | null => {
      // one that opens, closed in the hand: as large as the page lets it be, too
      if (!sideways && !(alone && phoneShell)) return null;
      return betweenFit(at, layAt, crisp, corners);
    },
    [sideways, layAt, corners, phoneShell, alone],
  );
  const between = useMemo(() => betweenOf(fitRoom, posed), [betweenOf, fitRoom, posed]);
  const betweenSize = useMemo(
    () =>
      between === null
        ? undefined
        : { n: between.scale, times: Math.floor((between.scale * room.dpr * 10) / between.dpr) / 10 },
    [between, room.dpr],
  );
  // the real size never larger than Fit where it would stand in the stage (`realWithin`)
  const realStep = useRealStep(presenter, pose, views, room.dpr);
  const real = useMemo(
    () =>
      realWithin(realStep, fit, (n) => {
        const s = standsIn(sceneAt(n), fitRoom);
        return s.x && s.y;
      }),
    [realStep, fit, sceneAt, fitRoom],
  );
  // the pixel ratio the phone is laid out at: the room's, but at the least scale for Fit (or a scale at most), the
  // poses' own where even that overflows (`posesFit`), and between two scales the one that brings it in
  const shrinks = phone.scale === 1 && (phone.size === "fit" || (typeof phone.size === "object" && !phone.size.above));
  const isBetween = betweenSize !== undefined && shownBetween(phone.size, phone.scale, { between: betweenSize, real });
  const shownDpr = isBetween && between !== null ? between.dpr : shrinks ? posed.dpr : room.dpr;
  const place = useCallback(
    (m: Measure, grow: boolean) => {
      store.getState().placeScale(m, grow);
    },
    [store],
  );
  // a change laid out (scale, room, menu, immersive view): the phone eased in from where it stood (before "as large as
  // fits" takes the new room below, whose own change eases on from there)
  useLayoutEffect(() => {
    transition.after(() => {
      centreDisplay(area.current, box.current);
    });
  }, [transition, area, box, phone.scale, shownDpr, room, panelOpen, immersive.on]);
  // the display mounts once the core runs, after the layout above: centred again when it appears
  useEffect(() => {
    const b = box.current;
    if (!b || typeof MutationObserver !== "function") return;
    let had = seenScreen(b) !== null;
    const watch = new MutationObserver(() => {
      const has = seenScreen(b) !== null;
      if (has && !had) centreDisplay(area.current, b);
      had = has;
    });
    watch.observe(b, { childList: true, subtree: true });
    return () => {
      watch.disconnect();
    };
  }, [area, box]);
  const ownSize = alone ? presenter.face.poses[pose]?.id : undefined;
  useMeasured(
    {
      fit,
      ...(betweenSize === undefined ? {} : { between: betweenSize }),
      real,
      tall: room.height > room.width,
      ...(ownSize === undefined ? {} : { pose: ownSize }),
    },
    room,
    place,
  );

  // Ctrl and the wheel, or a trackpad's pinch, over the stage: a size step; two fingers: a step per threshold
  // (`./sizeMotion.ts`)
  const stepSize = useCallback(
    (dir: 1 | -1) => {
      store.getState().runCommand(dir > 0 ? "zoom-in" : "zoom-out");
    },
    [store],
  );
  // the box, its holder (for a pinch's hint) and its display's centre in its own pixels (the hint's centre)
  useLayoutEffect(() => {
    const b = box.current;
    transition.motion.attach(b, b?.parentElement ?? null, () => {
      const lcd = boxOf(seenScreen(b));
      const at = boxOf(b);
      if (!lcd || !at || !b || b.offsetWidth === 0) return null;
      const k = at.width / b.offsetWidth;
      return { x: (lcd.left + lcd.width / 2 - at.left) / k, y: (lcd.top + lcd.height / 2 - at.top) / k };
    });
    return () => {
      transition.motion.attach(null);
    };
  }, [transition, box]);
  useSizeGestures(area, stepSize, core, phoneUi, transition.motion, phone.scale);
  // the keyboard's focus on the phone as drawn, with where typing goes marked on it
  const { stageCame } = phoneUi;
  useEffect(() => {
    stageCame();
  }, [stageCame]);
  useTyping(box);
  // a button of the install card pressed with the pointer: the keyboard back to the phone, whose keys come next
  const toPhone = (e: MouseEvent) => {
    if (e.detail > 0 && (e.target as Element).closest("button") !== null) phoneUi.focusStage();
  };

  // the scene at the scale shown (laid out again only when it, the skin or the room changes, not per report), and the
  // corner by it, kept to the scales there are
  const scene = useMemo(
    () => (shownDpr === room.dpr ? sceneAt(phone.scale) : layAt(phone.scale, shownDpr)),
    [sceneAt, layAt, phone.scale, shownDpr, room.dpr],
  );
  // the privacy card (`../../privacy`): the free width at the phone's left with the stage `extra` px taller, and the
  // room the card takes above the stage where there is none
  const besideAt = useCallback(
    (extra: number) => {
      const w = () => {
        if (phone.size !== "fit") return scene.w;
        const taller = { ...fitRoom, height: room.height + extra };
        const crisp = { scale: fitScale(taller, sceneAt, corners), dpr: room.dpr };
        const at = betweenOf(taller, crisp) ?? crisp;
        return layAt(at.scale, at.dpr).w;
      };
      return (room.width - w()) / 2;
    },
    [phone.size, sceneAt, layAt, betweenOf, room, fitRoom, corners, scene.w],
  );
  const [privacyAbove, setPrivacyAbove] = useState(0);
  // a finger's touch areas (`../../../model/skin/touch.ts`): the scene shown and the reach at this screen's density
  // (CSS pixels per millimetre), read at the finger's down
  const density = useDensity(room.dpr);
  const reach = useMemo(() => reachOf(density.perMm / Math.max(room.dpr, 1)), [density, room.dpr]);
  useEffect(() => {
    onTouchAt({ scene, reach });
  }, [onTouchAt, scene, reach]);
  const [touchAreas] = useState(touchAreasAsked);
  // a scene larger than the stage (a size chosen) scrolls; one within it has its box's overhang (the picture's ground)
  // cut at the stage's edges, so nothing scrolls
  const { stands, over } = useMemo(
    () => ({ stands: standsIn(scene, room), over: overhang(scene, room) }),
    [scene, room],
  );
  const larger = !stands.x || !stands.y;
  // the float shape shown: the first that leaves the keys and screens clear (none: the smallest); the handle apart
  const clearAt = larger ? 0 : corners.findIndex((set) => allClear(scene, room, set));
  const chosen = clearAt < 0 ? corners.length - 1 : clearAt;
  const { handleAside } = floatingShape(chosen, { immersive: immersive.on });
  // the asks take no room from the phone and stand over none of its keys, or in the column where that is kept
  const power = phone.face.names.indexOf("power");
  // from the room's own top edge, below the restart card
  const asksTop = band ? (docks.top > 0 ? 0 : BAND_INSET) : inset + (cardsH > 0 ? cardsH + BAND_INSET : 0);
  const asks = useMemo(() => {
    if (docks.right > 0) {
      const right = room.width + docks.right - inset;
      return { left: right - column, right, top: asksTop, foot: room.height - inset };
    }
    return asksSpan(scene, room, {
      band,
      inset: band ? BAND_INSET : inset,
      top: asksTop,
      column,
      tall: asksH,
      power,
    });
  }, [docks.right, asksTop, column, scene, room, band, inset, asksH, power]);
  // what floats, measured as drawn: the sideways phone's controls, the handle
  const aside = useRef<HTMLDivElement>(null);
  const handle = useRef<HTMLButtonElement>(null);
  useMeasureFloater(aside, profile, "aside", asideShown, asideSize);
  useMeasureFloater(aside, profile, "status", asideShown && sideways, statusSize);
  useMeasureFloater(aside, profile, "controls", asideShown && sideways, controlsSize);
  useMeasureFloater(handle, profile, "handle", immersive.away);
  // the corner's install queue above the status bar while it is back, sliding with it
  const risen = immersive.on && immersive.peek && lift > 0 ? `0 ${-lift}px` : undefined;
  const handleWords =
    immersive.unseen > 0
      ? `Show bars (${String(immersive.unseen)} new ${immersive.unseen === 1 ? "notice" : "notices"})`
      : "Show bars";

  // toasts keep clear of every key and screen shown (the kit's lane, `toastLane`); on a phone larger than the stage
  // nowhere on it; or in a band a bar reserves (`./toastBands.ts`), in the immersive view where the bars stand when
  // back (they come back while a toast shows)
  const bands = useContext(BandsContext);
  const bandsAt = useBandsVersion(bands);
  const [toasts, setToasts] = useState<ToastRoom | null>(null);
  useLayoutEffect(() => {
    const box = bandOf(area.current);
    if (!box) return;
    // the room the phone is laid out in: the stage less what stands beside it
    const at = {
      left: box.left,
      top: box.top + docks.top,
      width: box.width - docks.right,
      height: box.height - docks.top - docks.bottom,
    };
    const rest = immersive.on;
    setToasts({
      stage: at,
      clear: larger
        ? () => false
        : (b) => keysClear(scene, room, { x: b.left - at.left, y: b.top - at.top, w: b.width, h: b.height }),
      bar: bands?.at("top")?.(rest) ?? bands?.at("bottom")?.(rest) ?? null,
      // the phone on the whole screen: a non-error notice held for the menu's badge, never drawn over it
      quiet: immersive.on,
    });
  }, [
    area,
    room,
    scene,
    larger,
    immersive.on,
    bands,
    bandsAt,
    panelOpen,
    docked,
    docks.top,
    docks.right,
    docks.bottom,
    // an ask come or gone: a toast that stands there makes way
    asksH,
  ]);
  useToastRoom(toasts);

  return (
    // a finger is the stage area's, on the phone and the ground round it where the side keys reach (`stageTouch`); on
    // an iPhone the area is the tap's label, whose click ticks
    <TapArea
      lift={phoneUi.lift}
      ref={area}
      className="relative min-w-0 flex-1"
      style={privacyAbove > 0 ? { marginTop: `${privacyAbove}px` } : undefined}
      data-stage-area=""
      data-surface="stage"
      data-escape={facts !== null && immersive.on ? "leaves" : undefined}
      {...fingers}
    >
      {/* two fingers on the stage step its size (`./SizeControl.tsx`), never the page's zoom */}
      <div
        // a phone held sideways fills the stage to a part of a pixel: within it nothing is to scroll
        className={cn(
          "absolute left-0 touch-pan-x touch-pan-y bg-stage",
          sideways && !larger ? "overflow-hidden" : "overflow-auto",
        )}
        style={{
          top: `${String(docks.top)}px`,
          right: `${String(docks.right)}px`,
          bottom: `${String(docks.bottom)}px`,
        }}
        data-phone-scroll=""
        onClick={(e) => {
          // the immersive view: a tap on the stage's ground (outside every key's area, not on a control) brings the
          // bars back
          if (!immersive.away) return;
          const t = e.target as HTMLElement;
          if (t.closest("button, a, input, [role=group]")) return;
          const b = box.current;
          const at = pointOf(e);
          if (b && stageHitAt(presenter, scene, b, at.x, at.y) !== null) return;
          immersive.show();
        }}
      >
        {/* the stage's lights stack here beneath the phone, clipped, so they never make the stage scroll */}
        <div className="isolate flex min-h-full min-w-min flex-col items-center justify-center overflow-clip p-1">
          {/* the scene's box: the stage */}
          <div
            className="relative"
            style={over.x > 0 || over.y > 0 ? { margin: `${-over.y / 2}px ${-over.x / 2}px` } : undefined}
            data-scene-host=""
          >
            {/* a finger on the phone presses and holds its keys at once (no pan, zoom, double tap or callout), except
                that a drag on a phone larger than the stage still scrolls it */}
            <div
              ref={box}
              className={cn(
                "relative outline-hidden select-none [-webkit-touch-callout:none]",
                larger ? "touch-pan-x touch-pan-y" : "touch-none",
                styles.stageFocus,
                // off for its card: its screens dark, as with its battery out
                cardOff !== null && cardOffScreens,
              )}
              data-phone-keys=""
              role="application"
              aria-roledescription="phone"
              aria-label="The phone (typing presses its keys)"
              tabIndex={0}
              onPointerDown={() => {
                phoneUi.focusStage();
              }}
            >
              <SceneView presenter={presenter} scene={scene} status={phone.status} />
              {touchAreas ? <TouchAreas scene={scene} reach={reach} /> : null}
              {facts !== null && facts.words.length > 0 && facts.pose === pose ? (
                <WholeWords phone={phone} facts={facts} box={box} />
              ) : null}
              {silent ? <StorageNote box={box} /> : <CardOff box={box} covered={sheetOver} />}
            </div>
            {/* beside the phone's keys, not among them: a finger on its button presses no key */}
            <EmptyBattery box={box} covered={sheetOver} onPlugged={phoneUi.focusStage} />
            {sideways && phone.face.displays.every((d) => d.touch !== true) ? (
              <UntouchedWhole box={box} worded={phone.face.names.includes("cba1")} />
            ) : null}
            <OffNote box={box} covered={sheetOver} onPressed={phoneUi.focusStage} />
          </div>
        </div>
      </div>
      {/* the privacy notice, once, to a browser that has not seen it: beside the phone at the stage's top left, else
          above the stage */}
      <PhonePrivacyCard beside={besideAt} onAbove={setPrivacyAbove} />
      <MediaAccessDialog />
      {/* beside the phone: on an upright phone's window the restart card in a band at the stage's top and the install
          queue in one at its foot (rising with the status bar while the immersive view's bars are back); else a column
          at its right, the card at its top and the queue at its foot, above a sideways phone's status and controls. The
          asks under the card, over the stage */}
      {band ? (
        <>
          <div
            ref={cards}
            className={cn("pointer-events-none absolute z-(--z-raised)", cardsWait)}
            style={{
              top: `${String(BAND_INSET)}px`,
              left: `${String(BAND_INSET)}px`,
              right: `${String(BAND_INSET)}px`,
            }}
            data-stage-cards=""
          >
            <RestartBar />
          </div>
          <div
            ref={asksAt}
            className="pointer-events-none absolute z-(--z-raised) flex flex-col gap-2"
            style={{
              top: `${String(BAND_INSET + (docks.top > 0 ? cardsH + BAND_INSET : 0))}px`,
              left: `${String(asks.left)}px`,
              right: `${String(room.width - asks.right)}px`,
              maxHeight: `${String(asks.foot - asks.top)}px`,
            }}
            data-stage-asks=""
          >
            <MediaAskBar />
          </div>
          <div
            ref={queueBand}
            className={cn(
              "pointer-events-none absolute z-(--z-raised) flex max-h-1/2 flex-col justify-end",
              immersive.on && RISE,
              queueWaits,
            )}
            style={{
              left: `${String(BAND_INSET)}px`,
              right: `${String(BAND_INSET)}px`,
              bottom: `${String(BAND_INSET)}px`,
              translate: risen,
            }}
            data-stage-corner=""
            onClick={toPhone}
          >
            {queueOpen ? (
              <Suspense fallback={null}>
                <InstallBand />
              </Suspense>
            ) : null}
          </div>
        </>
      ) : (
        <div
          className={cn("pointer-events-none absolute z-(--z-raised) flex flex-col gap-3", immersive.on && RISE)}
          style={{
            top: `${String(inset)}px`,
            right: `${String(inset)}px`,
            bottom: `${String(inset + (asideAt === null ? 0 : asideAt.h + BAND_INSET))}px`,
            width: `${String(column)}px`,
            translate: risen,
          }}
          data-stage-corner=""
        >
          <div className="flex shrink-0 flex-col items-end gap-2">
            <div ref={cards} className={cn("w-full empty:hidden", cardsWait)} data-stage-cards="">
              <RestartBar />
            </div>
            <div
              ref={asksAt}
              className="flex flex-col gap-2"
              style={{
                width: `${String(asks.right - asks.left)}px`,
                maxHeight: `${String(asks.foot - asks.top)}px`,
                marginTop: `${String(asks.top - asksTop)}px`,
                marginRight: `${String(room.width + docks.right - inset - asks.right)}px`,
              }}
              data-stage-asks=""
            >
              <MediaAskBar />
            </div>
          </div>
          <div className={cn("mt-auto flex min-h-0 flex-col justify-end", queueWaits)} onClick={toPhone}>
            {queueOpen ? <Suspense fallback={null}>{phoneShell ? <InstallLow /> : <InstallColumn />}</Suspense> : null}
          </div>
        </div>
      )}
      {/* a sideways phone's window: the status over its controls in the stage's bottom right corner, the bar's toggle
          beside them (away in the immersive view, back with its bars) */}
      {asideShown ? (
        <div
          ref={aside}
          className="pointer-events-none absolute right-(--chrome-inset) bottom-(--chrome-inset) left-(--chrome-inset) z-(--z-raised) flex flex-col items-end justify-end gap-2"
          data-stage-controls=""
        >
          {stageControls("aside", phone).map((c) => (
            <c.View key={c.id} phone={phone} compact={false} place="aside" />
          ))}
        </div>
      ) : null}
      {/* the immersive view's handle, a target tall, that brings the bars back where they come back: on a phone's
          window the bar's tab in the stage's bottom right corner (`floatingSets`), else a pill at the stage's top edge,
          in its middle, or in its left corner where a key is under the middle (`handleBox`) */}
      {immersive.away ? (
        <Tip tip={handleWords} side={phoneShell ? "left" : "bottom"}>
          <button
            ref={handle}
            type="button"
            className={cn(
              interactive({ focus: "inside", fill: phoneShell ? "quiet" : "none", icon: "xs" }),
              "group absolute z-(--z-chrome) flex",
              phoneShell
                ? "right-0 bottom-0 h-control w-target items-center justify-center rounded-tl-sm bg-background text-foreground [box-shadow:inset_1px_0_0_var(--border),inset_0_1px_0_var(--border)]"
                : cn(
                    "top-0 min-h-target w-16 items-start justify-center rounded-b-md pt-1.5",
                    handleAside ? "left-(--chrome-inset)" : "left-1/2 -translate-x-1/2",
                  ),
            )}
            data-bars-handle-at={phoneShell ? "corner" : handleAside ? "aside" : "middle"}
            aria-label={handleWords}
            data-bars-handle=""
            onClick={(e) => {
              immersive.show();
              // notices held: the menu opens on them (they stand at its top)
              if (immersive.unseen > 0) store.getState().setMenu(true);
              else if (e.detail > 0) phoneUi.focusStage();
            }}
          >
            {phoneShell ? (
              <ChevronUpIcon aria-hidden="true" />
            ) : (
              <span
                aria-hidden="true"
                className={cn(
                  "h-1.5 rounded-full bg-foreground/45 shadow-thumb transition-colors duration-(--dur-fast) group-hover:bg-foreground/60 group-active:bg-foreground/70",
                  immersive.unseen > 0 ? "w-7" : "w-10",
                )}
              />
            )}
            {/* the held notices' count, within the handle's box (no key under it) */}
            {immersive.unseen > 0 ? (
              <HeldBadge n={immersive.unseen} className={phoneShell ? "-top-2 -left-2" : "static ml-1.5"} />
            ) : null}
          </button>
        </Tip>
      ) : null}
    </TapArea>
  );
}
