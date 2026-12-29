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
// - What the page has to say of the phone (`./StageNote.tsx`) stands at the stage's foot, in one strip
//   (`./NoteStrip.tsx`): on a phone's window the phone is laid out in the room it leaves, on a larger one only where it
//   would lie on the phone; what goes by itself in a moment never moves it.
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

import { useToastRoom, type ToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { cn } from "@ngfxe/ui-kit/utils";
import { laidBoxOf, laidPointOf, useLaid } from "@ngfxe/ui-kit/frame";

import type { Core } from "../../../core/types";
import type { CloseUpFacts } from "../../../model/skin/closeUp";
import { shownPose, shownViews } from "../../../model/skin/views";
import type { Presenter } from "../../../model/skin/presenter";
import {
  allClear,
  betweenFit,
  cornerBox,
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
import { fitsBetween, realWithin, shownBetween, sizedByPose, type Measure } from "../../../model/skin/size";
import { PILL_ROOM, pillWays, withPills } from "../../../model/skin/edgePills";
import { reachOf, type Reach } from "../../../model/skin/touch";
import { midDrag, type Room, type RoomChange, SETTLE_MS, useStageRoom } from "../../../shared/layout/room";
import {
  chromeInset,
  betweenClear,
  keepAtLeast,
  LEAST_CLEAR,
  noteTabWide,
  TAB_REACH,
  toastLaneSizes,
  useFloatProfile,
  useFloaters,
  useStageKeep,
} from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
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
import { EdgePills } from "../closeup/EdgePills";
import { TurnHint } from "../closeup/TurnHint";
import { UntouchedWhole } from "../closeup/UntouchedWhole";
import { useFullScreen } from "../closeup/useFullScreen";
import { WayOut } from "../closeup/WayOut";
import { WholeWords } from "../closeup/WholeWords";
import { useDrawnCorner } from "../face/corner";
import { useCases } from "../face/pictures";
import { KeyNames } from "../names/KeyNames";
import { useBarStowed } from "../shell/BarToggle";
import { BarsHandle } from "./BarsHandle";
import { CardOff, cardOffScreens, useCardOff } from "./CardOff";
import { asksSpan, lineOnPhone, sameDocks, useWhenQuiet } from "./docks";
import { useDrawnHeight } from "./drawnHeight";
import { EmptyBattery } from "./EmptyBattery";
import { StorageNote, useStorageSilent } from "./StorageNote";
import { SceneView } from "./SceneView";
import { SoundNote } from "./SoundNote";
import { NoteStripContext, useNoteStrip } from "./NoteStrip";
import { HeldBox, heldBox, heldRoom } from "./held";
import { useDensity, useRealStep, useSizeGestures } from "./SizeControl";
import type { StageTransition } from "./StageTransition";
import { seenScreen } from "./stageGeometry";
import { LidEdge } from "./LidEdge";
import { stageHitAt } from "./stageHit";
import { TapArea } from "./TapArea";
import { OffNote } from "./OffNote";
import { TelephoneNote } from "./TelephoneNote";
import { StartLine } from "./StartLine";
import { BandsContext, bandOf, useBandsVersion } from "./toastBands";
import { TouchAreas, touchAreasAsked } from "./TouchAreas";

/** The install card, a script of its own: most visits never open it. */
const card = () => import("../panels/InstallPanel").then((m) => m.InstallPanel);
const InstallColumn = chunk(() => card().then((Card) => () => <Card />));
const InstallBand = chunk(() => card().then((Card) => () => <Card at="band" />));
const InstallLow = chunk(() => card().then((Card) => () => <Card at="low" />));

/** The motion of what stands at the stage's foot (`translate`): the panels' timing. */
const RISE = "transition-[translate] duration-(--dur-panel) ease-(--ease-out)";

/** A band's inset from the stage's edges on a phone's window: the toasts' own. */
const BAND_INSET = 8;

/** The install queue's column at the stage's right: 40 % of the stage, 280 to 380 px. */
function queueColumn(width: number): number {
  return Math.round(Math.min(380, Math.max(280, width * 0.4)));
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
  const lcd = laidBoxOf(seenScreen(box));
  if (!scroller || !lcd) return;
  if (scroller.scrollWidth <= scroller.clientWidth && scroller.scrollHeight <= scroller.clientHeight) return;
  const s = laidBoxOf(scroller);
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
  /** A phone held sideways before a wide display. */
  facts?: CloseUpFacts | null;
}) {
  const store = useAppStore();
  const panelOpen = useApp((s) => s.menu.panelOpen);
  // off for a change of its memory card: what is being done (`./CardOff.tsx`), said unless the menu's sheet lies over
  // the phone
  const cardOff = useCardOff();
  // starting, while the browser's storage answers nothing: said before anything of its card
  const silent = useStorageSilent();
  const sheetOver = useApp((s) => s.menu.at === "sheet" && s.menu.sheetOpen);
  const { shell, menu: mode, turned } = useShellLayout();
  const rail = useRail();
  const phoneShell = shell === "phone";
  const docked = !phoneShell && mode === "dock";
  const stowed = useBarStowed();
  useLayoutEffect(() => {
    transition.dock(docked);
    transition.line(phoneShell && !immersive.on);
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
  // and at the stage's foot the strip of what is said of the phone
  const { turn: lies } = useLaid();
  const pose = shownPose(phone);
  const notes = useNoteStrip(phoneShell && (stowed || immersive.away));
  const [onPhone, setOnPhone] = useState(false);
  const noteRoom = notes.passes || !(phoneShell || onPhone) ? 0 : notes.height;
  const column = queueColumn(whole.width);
  const docks = useWhenQuiet(
    area,
    {
      top: band && cardsH > 0 ? cardsH + 2 * BAND_INSET : 0,
      right: !band && (queueOpen || cardsH > 0) ? column + inset : 0,
      bottom: (band && queueH > 0 ? queueH + 2 * BAND_INSET : 0) + noteRoom,
    },
    sameDocks,
  );
  // what has no room yet is not seen: it would lie over the phone
  const cardsWait = cardsH > 0 && (band ? docks.top : docks.right) === 0 && "invisible";
  const queueWaits = queueOpen && (band ? docks.bottom <= noteRoom : docks.right === 0) && "invisible";
  const free = useMemo(
    () => ({
      ...whole,
      width: Math.max(0, whole.width - docks.right),
      height: Math.max(0, whole.height - docks.top - docks.bottom),
    }),
    [whole, docks.top, docks.right, docks.bottom],
  );
  // the same room as the phone has it that lies on its side in a page that stands (`./held.tsx`): all that is the phone's
  // is laid out in `room`, what is the page's in `free`
  const room = useMemo(() => heldRoom(lies, free), [lies, free]);
  // the drawn phone's corners, the theme's: laid out again when the theme changes them
  const drawnCorner = useDrawnCorner();
  // a pose as laid out: a picture's with the buttons beside its case (`../../../model/skin/edgePills.ts`)
  const cases = useCases(presenter);
  const layPose = useCallback(
    (p: number, shown: readonly string[]) => (scale: number, dpr: number) =>
      withPills(
        presenter.layout({ pose: p, views: shown, scale, dpr, corner: drawnCorner }),
        presenter.face,
        room,
        cases,
      ),
    [presenter, room, cases, drawnCorner],
  );
  const layAt = useMemo(() => layPose(pose, views), [layPose, pose, views]);
  const sceneAt = useCallback((scale: number) => layAt(scale, room.dpr), [layAt, room.dpr]);
  const lift = immersive.lift;
  // the room "as large as fits" reads: the drawn phone keeps clear of the bars and the menu (its lights and glow reach
  // past its body); a picture keeps its crisp size
  const beside = useStageKeep(immersive.on);
  const drawn = presenter.kind === "generic";
  // held sideways in this position, its display across the stage: clear of the stage's edges, and at Fit between two
  // crisp scales where that is larger (`betweenFit`); upright and between two, clear of them by more
  const sideways = presenter.face.poses[pose]?.hold === "right";
  const alone = sizedByPose(presenter.face);
  // the ways that the buttons beside its case stand in: such a phone has the room for one at both ends
  const { across, down } = useMemo(() => pillWays(sceneAt(1)), [sceneAt]);
  const fitRoom = useMemo(() => {
    if (!sideways && !alone) return drawn ? { ...room, keep: beside } : room;
    const least = sideways ? LEAST_CLEAR : betweenClear(room.height);
    // an upright one on a phone's window: clear of its bar and of the glass's head alone
    const keep =
      phoneShell && !sideways ? { ...beside, top: LEAST_CLEAR, bottom: LEAST_CLEAR } : keepAtLeast(beside, least);
    const ends = keepAtLeast(keep, PILL_ROOM);
    return {
      ...room,
      keep: {
        ...keep,
        ...(across ? { left: ends.left, right: ends.right } : {}),
        ...(down ? { top: ends.top, bottom: ends.bottom } : {}),
      },
    };
  }, [room, beside, drawn, sideways, phoneShell, alone, across, down]);
  // what floats on the stage, in its possible shapes, the first leaving every key and screen clear: nothing (the
  // controls are the bars'), except on a phone's window the hidden bar's tab and, on an upright one, the toasts' lane
  // above the bar or along the top; the immersive view's handle at the top's middle or left corner; each as measured where drawn (`../../../shared/layout/occluders.ts`)
  const corners = useMemo(
    () =>
      floatingSets(free, {
        phone: phoneShell,
        turned,
        immersive: immersive.on,
        stowed,
        inset,
        rail,
        sizes: { ...floaters, lane: toastLaneSizes() },
      }).map((set) => set.map((b) => heldBox(lies, free, b))),
    [free, lies, floaters, inset, immersive.on, phoneShell, turned, stowed, rail],
  );
  // as large as every pose fits (each with its ticked views), so a phone keeps one size as it opens and closes; the
  // tallest pose decides, laid out below the least scale where even that overflows (`posesFit`), so at Fit the stage
  // never scrolls; a communicator is as large as the pose shown fits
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
        [{ p: pose, views }, ...otherPoses].map((o) => layPose(o.p, o.views)),
        corners,
      ),
    [fitRoom, pose, views, otherPoses, layPose, corners],
  );
  const fit = posed.scale;
  const betweenOf = useCallback(
    (at: FitRoom, crisp: PosesFit): PosesFit | null => {
      if (!fitsBetween(presenter.face, pose)) return null;
      return betweenFit(at, layAt, crisp, corners);
    },
    [presenter.face, pose, layAt, corners],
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
      const lcd = laidBoxOf(seenScreen(b));
      const at = laidBoxOf(b);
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
  // on a larger window the strip's room is the phone's until it would lie on it, then its own for as long as it stands
  const line = heldBox(lies, free, {
    x: 0,
    y: free.height - notes.height,
    w: free.width,
    h: notes.height,
  });
  const meets = notes.height > 0 && !notes.passes && (onPhone || lineOnPhone(scene, room, line, isBetween));
  if (meets !== onPhone) setOnPhone(meets);
  // the privacy card (`../../privacy`): the free width at the phone's left with the stage `extra` px taller, and the
  // room the card takes above the stage where there is none
  const besideAt = useCallback(
    (extra: number) => {
      const across = (s: Scene) => (lies === 0 ? s.w : s.h);
      const w = () => {
        if (phone.size !== "fit") return across(scene);
        const taller = { ...fitRoom, ...heldRoom(lies, { width: free.width, height: free.height + extra }) };
        const crisp = { scale: fitScale(taller, sceneAt, corners), dpr: room.dpr };
        const at = betweenOf(taller, crisp) ?? crisp;
        return across(layAt(at.scale, at.dpr));
      };
      return (free.width - w()) / 2;
    },
    [phone.size, sceneAt, layAt, betweenOf, room.dpr, free, lies, fitRoom, corners, scene],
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
      const right = free.width + docks.right - inset;
      return { left: right - column, right, top: asksTop, foot: free.height - inset };
    }
    // over a phone on its side in a page that stands: across the page's top
    if (lies !== 0)
      return { left: BAND_INSET, right: free.width - BAND_INSET, top: asksTop, foot: free.height - BAND_INSET };
    return asksSpan(scene, room, {
      band,
      inset: band ? BAND_INSET : inset,
      top: asksTop,
      column,
      tall: asksH,
      power,
    });
  }, [docks.right, asksTop, column, scene, room, free, lies, band, inset, asksH, power]);
  // a finger has more of the bar's tab than is drawn where nothing of the phone lies there
  const tabClear =
    phoneShell && !larger && allClear(scene, room, [heldBox(lies, free, cornerBox(free, TAB_REACH, rail))]);
  useEffect(() => {
    noteTabWide(tabClear);
  }, [tabClear]);
  // the corner's install queue above the status bar while it is back, sliding with it
  const risen = immersive.on && immersive.peek && lift > 0 ? `0 ${-lift}px` : undefined;
  // a computer's full screen: the way out of it, as over a display alone
  const wayOut = useFullScreen(immersive.on && shell === "desktop", immersive.show);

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
        : (b) => {
            const over = { x: b.left - at.left, y: b.top - at.top, w: b.width, h: b.height };
            return keysClear(scene, room, heldBox(lies, free, over));
          },
      bar: bands?.at("top")?.(rest) ?? bands?.at("bottom")?.(rest) ?? null,
      // the phone on the whole screen: a non-error notice held for the menu's badge, never drawn over it
      quiet: immersive.on,
    });
  }, [
    area,
    room,
    free,
    lies,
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
      <NoteStripContext value={notes.place}>
        {silent ? <StorageNote /> : <CardOff covered={sheetOver} />}
        <EmptyBattery covered={sheetOver} onPlugged={phoneUi.focusStage} />
        <OffNote covered={sheetOver} onPressed={phoneUi.focusStage} />
        <TelephoneNote covered={sheetOver} />
        <SoundNote quiet={immersive.on} />
        <TurnHint />
        <div
          className="absolute left-0"
          style={{
            top: `${String(docks.top)}px`,
            right: `${String(docks.right)}px`,
            bottom: `${String(docks.bottom)}px`,
          }}
          data-phone-room=""
        >
          <HeldBox turn={lies} room={free}>
            {/* two fingers on the stage step its size (`./SizeControl.tsx`), never the page's zoom */}
            <div
              // a phone held sideways fills the stage to a part of a pixel: within it nothing is to scroll
              className={cn(
                "absolute inset-0 touch-pan-x touch-pan-y bg-stage",
                sideways && !larger ? "overflow-hidden" : "overflow-auto",
              )}
              data-phone-scroll=""
              onClick={(e) => {
                // the immersive view: a tap on the stage's ground (outside every key's area, not on a control) brings the
                // bars back
                if (!immersive.away) return;
                const t = e.target as HTMLElement;
                if (t.closest("button, a, input, [role=group]")) return;
                const b = box.current;
                const at = laidPointOf(e);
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
                    <EdgePills phone={phone} scene={scene} />
                    <KeyNames phone={phone} scene={scene} room={room} />
                    {touchAreas ? <TouchAreas scene={scene} reach={reach} /> : null}
                    {facts !== null && facts.words.length > 0 && facts.pose === pose ? (
                      <WholeWords phone={phone} facts={facts} box={box} />
                    ) : null}
                    <StartLine at={scene.items[scene.anchor]?.screens[0]?.box} />
                    {facts !== null && facts.pose === pose && !facts.display.touch ? (
                      <UntouchedWhole
                        face={phone.face}
                        display={facts.display}
                        box={box}
                        at={scene.items[scene.anchor]?.screens[0]?.box}
                      />
                    ) : null}
                  </div>
                  {/* beside the phone's keys, not among them: a finger on one of these presses no key */}
                  <LidEdge phone={phone} presenter={presenter} scene={scene} free={(room.width - scene.w) / 2} />
                </div>
              </div>
            </div>
          </HeldBox>
        </div>
      </NoteStripContext>
      {notes.strip}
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
              right: `${String(free.width - asks.right)}px`,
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
              bottom: `${String(BAND_INSET + notes.height)}px`,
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
            bottom: `${String(inset + notes.height)}px`,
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
                marginRight: `${String(free.width + docks.right - inset - asks.right)}px`,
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
      {immersive.away && wayOut ? <WayOut esc={(facts?.leave.length ?? 0) > 0} /> : null}
      {immersive.away ? (
        <BarsHandle
          at={phoneShell ? "corner" : handleAside ? "aside" : "middle"}
          unseen={immersive.unseen}
          show={immersive.show}
        />
      ) : null}
    </TapArea>
  );
}
