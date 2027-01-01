// SPDX-License-Identifier: MPL-2.0
// A phone held sideways, close up (`../../../model/skin/closeUp.ts` lays it out): in place of the stage with the whole
// phone (`../stage/StageArea.tsx`), its display as large as the page lets it be and its keys drawn at a finger's
// size, with the page's own controls among them where no bar has them. The display alone can be made larger and smaller,
// in its frame between the keys (`./useDisplayZoom.ts`).
//
// A finger, the mouse, the pen and a rocked five-way key find their keys by the same scene as on the whole phone
// (`../PhoneUi.tsx`), so a key pressed here is that key of the phone. The page's controls lie beside the element whose
// keys are the phone's.

import {
  memo,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";

import type { Hands } from "../../../model/input/latch";
import {
  closeUpLayout,
  partBox,
  type CloseUpAsk,
  type CloseUpFacts,
  type CloseUpKey,
  type CloseUpLayout,
  closeUpScene,
  type KeysAt,
} from "../../../model/skin/closeUp";
import { KEYS_AT } from "../../../model/skin/shownAs";
import { keyTip } from "../../../model/skin/keycaps";
import { keyInfo, keyTitle, ownMark } from "../../../model/skin/keys";
import { CHEVRON } from "../../../model/skin/marks";
import type { Presenter } from "../../../model/skin/presenter";
import { contains, cornerBox, keysClear, shapeBox, type Box, type Scene } from "../../../model/skin/scene";
import { reachOf, type Reach } from "../../../model/skin/touch";
import { dimFactor } from "../../../model/status/status";
import { type ToastRoom, useToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { Tip, Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { boxOf, frameNow, laidBoxOf, pageTurned, useLaid } from "@ngfxe/ui-kit/frame";
import {
  FOOT_TAB,
  footTab,
  noteTabAxis,
  noteTabLies,
  TAB_AXIS,
  tabReach,
  useFloatProfile,
  useTabSize,
} from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import { bars as pageBars, safeInsets, useStageRoom, type Room } from "../../../shared/layout/room";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { MediaAccessDialog } from "../dialogs/MediaAccessDialog";
import { Lcd } from "../face/Lcd";
import { holdHandlers, isShownDown, letGoAll, usePhoneUi, type PhoneActs, type useStageTouch } from "../PhoneUi";
import { StartLine } from "../stage/StartLine";
import { CardOff, cardOffScreens, useCardOff } from "../stage/CardOff";
import { EmptyBattery } from "../stage/EmptyBattery";
import { sayShown } from "../stage/SceneView";
import { useDensity } from "../stage/SizeControl";
import { useTyping, type StageBars } from "../stage/StageArea";
import type { MovingPart } from "../stage/sizeMotion";
import type { StageTransition } from "../stage/StageTransition";
import { BandsContext, useBandsVersion } from "../stage/toastBands";
import { useWhenQuiet } from "../stage/docks";
import { HeldBox, heldBox, heldRoom } from "../stage/held";
import { NoteSeenContext, NoteStripContext, StripSeen, useNoteStrip } from "../stage/NoteStrip";
import { MediaNote } from "../stage/MediaNote";
import { OffNote } from "../stage/OffNote";
import { RestartNote } from "../stage/RestartNote";
import { useSaysBack } from "../stage/BackNote";
import { SoundNote } from "../stage/SoundNote";
import { StorageNote, useStorageSilent } from "../stage/StorageNote";
import { TapArea } from "../stage/TapArea";
import styles from "./CloseUp.module.css";
import { KeyPrint, printSize, signsNamed, together } from "./KeyPrint";
import { tapByKey } from "./keyboardTap";
import { usePressedPlace } from "./pressedPlace";
import { SignLines } from "./SignLines";
import { useDisplayZoom } from "./useDisplayZoom";
import { useFullScreen } from "./useFullScreen";
import { WayOut } from "./WayOut";
import { WordCopy } from "./WordCopy";

/** What the view decides of a close up beside its room. */
export type CloseUpChoice = Omit<
  CloseUpAsk,
  "w" | "h" | "dpr" | "letters" | "programs" | "copied" | "ends" | "corner" | "open" | "bar" | "foot" | "away"
>;

interface CloseUpProps {
  /** Where the keys go: the core, or what holds some of them down for the next one. */
  hands: Hands;
  latched: ReadonlySet<number>;
  /** Its Caps key, while its letters are capitals. */
  caps: number | null;
  phone: PhoneSession;
  presenter: Presenter;
  views: readonly string[];
  facts: CloseUpFacts;
  choice: CloseUpChoice;
  /** A phone's window. */
  own: boolean;
  fingers: ReturnType<typeof useStageTouch>;
  transition: StageTransition;
  area: RefObject<HTMLDivElement | null>;
  box: RefObject<HTMLDivElement | null>;
  onTouchAt: (at: { scene: Scene; reach: Reach }) => void;
  bars: StageBars;
}

/** The least height a notice has at the foot of such a window, CSS pixels. */
const FOOT = 56;
/** The corners of a key, CSS pixels (`.key`). */
const CORNER = 6;
/** What a close up keeps free at both ends where the bar is at neither, CSS pixels. */
const END = 6;

/** Whether a close up leaves `box` of the stage clear. It begins at the stage's top, and goes on past its foot where the
 *  glass keeps that for itself, so it isn't in the stage's middle as a phone's pictures are. */
const laidClear = (scene: Scene, box: Box) => keysClear(scene, { width: scene.w, height: scene.h }, box);

const placed = (b: Box) => ({ left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` });

export function CloseUp({
  hands,
  latched,
  caps,
  phone,
  presenter,
  views,
  facts,
  choice,
  own,
  fingers,
  transition,
  area,
  box,
  onTouchAt,
  bars,
}: CloseUpProps) {
  const ui = usePhoneUi();
  const { face, status } = phone;
  const panelOpen = useApp((s) => s.menu.panelOpen);
  const sheetOver = useApp((s) => s.menu.at === "sheet" && s.menu.sheetOpen);
  const whole = useStageRoom(panelOpen, area, transition, !bars.shown);
  // what is said of the phone has its strip at the stage's foot, the phone the rest, as it lies in it (`../stage/held.tsx`)
  const { turn: lies, foot } = useLaid();
  const notes = useNoteStrip(bars);
  // a note that needs none but where it would lie on a key or a display, and does: until it goes
  const [meets, setMeets] = useState(false);
  const gives = notes.gives === "all" || (notes.gives === "clear" && meets);
  const noteRoom = gives ? notes.height : 0;
  const said = useWhenQuiet(area, noteRoom);
  const noteSeen = said >= noteRoom;
  const free = useMemo(() => ({ ...whole, height: Math.max(0, whole.height - said) }), [whole, said]);
  const room = useMemo(() => heldRoom(lies, free), [lies, free]);
  const [letters, setLetters] = useState(false);
  const [programs, setPrograms] = useState(false);
  const copied = useApp((s) => s.commandWords[phone.key] === true);
  const store = useAppStore();
  const cardOff = useCardOff();
  const silent = useStorageSilent();
  const rail = useRail();
  // its keys leave no room beside them for these words: the bar alone says them (`../stage/BackNote.tsx`)
  const saysBack = useSaysBack() && bars.shown && rail === null;
  // beside the bar the display goes up to it; with the bar hidden its tab has that end of the page, or the strip of its
  // height at the page's foot. Its place there is kept from the first, so that nothing moves as the bar goes and comes
  const tab = useTabSize(useFloatProfile()) ?? (own && rail === null ? footTab() : null);
  const stowedTab = bars.shown ? null : tab;
  /** What a room of the stage beside such a tab has free at its ends, and of its corner. */
  const beside = useCallback(
    (at: Room, by: typeof tab): Pick<CloseUpAsk, "ends" | "corner"> => {
      if (!own || foot === "bottom") return { ends: [END, END], corner: null };
      const [far, near] = [2, Math.max(2, by?.w ?? 0)];
      return {
        ends: foot === "right" ? [far, near] : [near, far],
        corner:
          by === null
            ? null
            : heldBox(
                lies,
                at,
                // at a page's side a finger has more of it than is drawn
                cornerBox(at, rail === null ? by : { w: by.w, h: Math.max(by.h, tabReach(rail).h) }, rail),
              ),
      };
    },
    [own, foot, lies, rail],
  );
  // what the glass keeps for itself at the foot of a page on its side, where nothing is under the stage: all of it, and
  // how much of that lies under the stage's end, where the display goes on; and at the side of the page the bar is at,
  // which the stage keeps free itself once the bar is hidden
  const [kept, setKept] = useState({ foot: 0, under: 0, side: 0 });
  useLayoutEffect(() => {
    const at = boxOf(area.current);
    const safe = safeInsets();
    const foot = rail === null || lies !== 0 || at === undefined ? 0 : safe.bottom;
    const past = foot === 0 || at === undefined ? 0 : frameNow().height - at.top - at.height;
    setKept({
      foot: Math.max(0, foot - Math.max(0, past - foot)),
      under: Math.max(0, Math.min(foot, past)),
      // the bar of a page that turned itself lies beside it, that of one the system turned takes it in
      side: rail === null || pageTurned() ? 0 : safe[rail],
    });
  }, [area, whole, rail, lies]);
  const bar = own && foot !== "bottom" ? Math.max(0, pageBars().line - kept.side) : 0;
  /** What a room of the stage has free with the tab along the page's foot, in what the glass keeps for itself there. */
  const over = useCallback(
    (at: Room): Pick<CloseUpAsk, "ends" | "corner"> => ({
      ends: [2, 2],
      corner: { x: 0, y: at.height + kept.under - kept.foot, w: FOOT_TAB.w, h: kept.foot },
    }),
    [kept],
  );
  // the tab lies there where the display between its keys is larger so than beside the tab at the page's side, whatever
  // of the phone's keys is shown now, the bar or its tab
  const tabLies = useMemo(() => {
    if (!own || rail !== "left" || lies !== 0 || tab === null || kept.foot < FOOT_TAB.h) return false;
    const at = bars.shown ? { ...whole, width: whole.width + bar } : whole;
    const across = (free: Pick<CloseUpAsk, "ends" | "corner">) =>
      closeUpLayout(face, facts, {
        ...choice,
        ...free,
        keysAt: "beside",
        w: at.width,
        h: at.height + kept.under,
        dpr: at.dpr,
        letters: false,
        programs: false,
        copied: false,
        open: null,
        bar,
        foot: kept.foot,
        away: 0,
      }).display.w;
    return across(over(at)) > across(beside(at, tab)) + 1;
  }, [own, rail, lies, tab, kept, bars.shown, whole, bar, face, facts, choice, over, beside]);
  useLayoutEffect(() => {
    noteTabLies(tabLies);
  }, [tabLies]);
  useLayoutEffect(
    () => () => {
      noteTabLies(false);
    },
    [],
  );
  // the bar beside the keys takes its room from their size, never from their places: they lie as with the bar hidden
  const open = useMemo<CloseUpAsk["open"]>(() => {
    if (!own || foot === "bottom" || !bars.shown) return null;
    const at = lies === 0 ? { ...free, width: free.width + bar } : { ...free, height: free.height + bar };
    return { w: heldRoom(lies, at).width, ...(tabLies ? over(at) : beside(at, tab)) };
  }, [own, foot, bars.shown, bar, lies, free, tabLies, over, beside, tab]);
  const layout = useMemo(() => {
    const lay = (atFoot: number) =>
      closeUpLayout(face, facts, {
        ...choice,
        w: room.width,
        h: room.height - atFoot + kept.under,
        dpr: room.dpr,
        letters,
        programs,
        copied,
        ...(tabLies && stowedTab !== null ? over(free) : beside(free, stowedTab)),
        open,
        bar,
        foot: kept.foot,
        away: atFoot > 0 ? Math.max(0, pageBars().line - atFoot) : 0,
      });
    if (foot !== "bottom" || stowedTab === null) return lay(0);
    if (own) return lay(stowedTab.h);
    // on a computer's full screen only where the tab would lie on it
    const whole = lay(0);
    const clear = laidClear(closeUpScene(facts, whole, 1, room.dpr), cornerBox(room, stowedTab));
    return clear ? whole : lay(stowedTab.h);
  }, [
    face,
    facts,
    choice,
    room,
    free,
    own,
    foot,
    stowedTab,
    letters,
    programs,
    copied,
    tabLies,
    over,
    beside,
    open,
    bar,
    kept,
  ]);

  const { arrangement } = choice;
  const density = useDensity(room.dpr);
  const reach = useMemo(() => reachOf(density.perMm / Math.max(room.dpr, 1)), [density, room.dpr]);
  const unsaid = useRef<() => void>(undefined);
  const tell = useCallback(
    (scene: Scene) => {
      onTouchAt({ scene, reach });
      unsaid.current?.();
      unsaid.current = sayShown(presenter, scene);
    },
    [onTouchAt, reach, presenter],
  );
  useEffect(() => () => unsaid.current?.(), []);
  const frame = useRef<HTMLDivElement>(null);
  const holder = useRef<HTMLDivElement>(null);
  const screen = useRef<HTMLDivElement>(null);
  const parts = useCallback(() => movingParts(box.current, screen.current), [box]);
  const {
    on: shown,
    scene,
    scale,
    fits,
    scrolled,
  } = useDisplayZoom({
    phone,
    presenter,
    views,
    facts,
    layout,
    room,
    whole,
    transition,
    hands,
    ui,
    area,
    board: box,
    frame,
    holder,
    screen,
    parts,
    tell,
  });
  // the display as far as it is seen, and its words, which go with it
  const display = scene.items[0]?.screens[0]?.box ?? layout.display;
  const { w: across, h: down } = shown.at;
  const wordKeys = useMemo(
    () =>
      layout.keys.flatMap((k) =>
        k.look === "word" && k.part !== undefined
          ? [{ ...k, shape: { rect: partBox(facts, k.part, { x: 0, y: 0, w: across, h: down }) } }]
          : [],
      ),
    [layout, facts, across, down],
  );
  const line = heldBox(lies, free, { x: 0, y: free.height - notes.height, w: free.width, h: notes.height });
  const on = notes.height > 0 && notes.gives === "clear" && (meets || !laidClear(scene, line));
  if (on !== meets) setMeets(on);
  // the arrow of the hidden bar in line with the keys under it, or as far from the page's end as in the bar. The page's
  // end may be past the stage's
  const { axis: inColumn } = layout;
  const arrow = [...(inColumn === null ? [] : [inColumn]), TAB_AXIS - kept.side].find(
    (at) => own && !tabLies && laidClear(scene, heldBox(lies, free, cornerBox(free, tabReach(rail, at), rail))),
  );
  const axis = arrow === undefined ? null : arrow + kept.side;
  useEffect(() => {
    noteTabAxis(axis);
  }, [axis]);

  // the keys leave with what holds them: no key stays down in the phone
  const latest = useRef(ui);
  useEffect(() => {
    latest.current = ui;
  });
  useEffect(
    () => () => {
      letGoAll(hands, latest.current);
    },
    [hands, facts, arrangement, letters, programs],
  );
  const { stageCame } = ui;
  useEffect(() => {
    stageCame();
  }, [stageCame]);
  useTyping(box);

  // the programs' names in one size, and the command keys' beside them
  const words = useMemo(
    () =>
      together(
        layout.keys.flatMap((k) =>
          k.look === "cap" && facts.programs.includes(k.key)
            ? [{ name: face.names[k.key] ?? "", title: face.titles?.[k.key] ?? "", w: shapeBox(k.shape).w }]
            : [],
        ),
        13,
      ),
    [layout, facts, face],
  );
  const board = boardPrint([layout.swap, layout.programs], words);
  const names = useMemo(
    () =>
      signsNamed(
        layout.keys.flatMap((k) => {
          const name = face.names[k.key] ?? "";
          const mark = k.look === "cap" ? ownMark(name, face) : undefined;
          const { w, h } = shapeBox(k.shape);
          return mark === undefined ? [] : [{ mark, name, title: face.titles?.[k.key] ?? keyTitle(name, face), w, h }];
        }),
      ),
    [layout, face],
  );
  const isDown = (key: number) =>
    isShownDown(ui, status, key) || latched.has(key) || key === caps || ui.awaited === key;
  const chr = face.typing?.third;
  const withChr = chr !== undefined && isDown(chr);
  const bindings = useApp((s) => s.keymap?.bindings);
  const tipOf = ({ key, look }: CloseUpKey) => {
    const name = face.names[key] ?? "";
    const signed = ownMark(name, face) !== undefined || facts.edges.includes(key) || facts.power.includes(key);
    return look === "cap" && signed ? keyTip(name, bindings?.[name] ?? [], face) : null;
  };
  const cap = (k: CloseUpKey, i: number) => (
    <Key
      key={`${String(k.key)}-${k.look}-${String(i)}`}
      k={k}
      down={isDown(k.key)}
      hands={hands}
      acts={ui.acts}
      face={face}
      facts={facts}
      dpr={room.dpr}
      words={words}
      names={names}
      withChr={withChr}
      tip={tipOf(k)}
    />
  );
  const pressed = ui.held.size > 0;
  // the programs' keys are in the digits' place until a key is pressed, one of theirs or another, or their own key
  // once more: never by themselves, under a finger on its way
  const used = useRef(false);
  useEffect(() => {
    if (!programs) return;
    if (pressed) {
      used.current = true;
      return;
    }
    if (!used.current) return;
    const timer = setTimeout(() => {
      used.current = false;
      setPrograms(false);
    }, 0);
    return () => {
      clearTimeout(timer);
    };
  }, [programs, pressed]);
  const wayOut = useFullScreen(choice.bare);
  // what the page has to say: on a phone's page on its side over the keys under the display, on one that stands over the
  // bar, else in the band the bars keep for it (`../stage/toastBands.ts`)
  const bands = useContext(BandsContext);
  const bandsAt = useBandsVersion(bands);
  const [toasts, setToasts] = useState<ToastRoom | null>(null);
  useLayoutEffect(() => {
    const at = boxOf(area.current);
    if (at === undefined) return;
    // over the keys under the display; where they are at its sides, over the display's own foot
    const { x, y, w, h } = layout.display;
    const under = Math.min(y + h, at.height - FOOT);
    setToasts(
      rail !== null
        ? {
            stage: { left: at.left, top: at.top + under, width: at.width, height: at.height - under },
            clear: (b) =>
              laidClear(
                scene,
                heldBox(lies, free, { x: b.left - at.left, y: b.top - at.top, w: b.width, h: b.height }),
              ),
            bar: null,
            over: under < y + h && lies === 0 ? { left: at.left + x, top: at.top + y, width: w, height: h } : null,
            quiet: bars.quiet,
          }
        : {
            stage: { left: at.left, top: at.top, width: at.width, height: at.height },
            clear: () => own,
            bar: bands?.at("top")?.(!bars.shown) ?? bands?.at("bottom")?.(!bars.shown) ?? null,
            quiet: bars.quiet,
          },
    );
  }, [area, layout, scene, room, free, lies, rail, own, bands, bandsAt, bars.shown, bars.quiet]);
  useToastRoom(toasts);
  return (
    <>
      {rail === null ? null : (
        // the glass beside a notch, where no bar stands: a finger beside a key at the stage's end has that key
        <TapArea
          lift={ui.lift}
          ref={null}
          className={cn("absolute inset-y-0", rail === "right" ? "left-0 w-(--safe-left)" : "right-0 w-(--safe-right)")}
          data-beside-stage=""
          {...fingers}
        >
          {null}
        </TapArea>
      )}
      <TapArea
        lift={ui.lift}
        ref={area}
        className="relative min-w-0 flex-1 bg-stage"
        data-stage-area=""
        data-surface="stage"
        data-close-up={arrangement}
        data-escape={choice.bare ? "leaves" : undefined}
        {...fingers}
      >
        <NoteStripContext value={notes.place}>
          {silent ? <StorageNote /> : <CardOff covered={sheetOver} />}
          <EmptyBattery covered={sheetOver} onPlugged={ui.focusStage} />
          <OffNote covered={sheetOver} onPressed={ui.focusStage} />
          <NoteSeenContext value={noteSeen}>
            <MediaNote covered={sheetOver} onPressed={ui.focusStage} />
          </NoteSeenContext>
          <RestartNote covered={sheetOver || bars.quiet} onPressed={ui.focusStage} />
          <SoundNote quiet={bars.quiet} waits={saysBack} />
          <HeldBox turn={lies} room={free}>
            <div
              ref={box}
              className={`${styles.board ?? ""} ${cardOff === null ? "" : cardOffScreens}`}
              data-phone-keys=""
              role="application"
              aria-roledescription="phone"
              aria-label={
                facts.cells.length > 0 || !facts.display.touch ? "The phone (typing presses its keys)" : "The phone"
              }
              tabIndex={0}
              onPointerDown={() => {
                ui.focusStage();
              }}
            >
              <div
                ref={frame}
                className={cn(styles.frame, !facts.display.touch && styles.panned, !choice.mouse && styles.fingers)}
                style={{
                  ...placed(shown.frame),
                  overflowX: shown.larger.x ? "auto" : "hidden",
                  overflowY: shown.larger.y ? "auto" : "hidden",
                }}
                data-phone-scroll=""
                onScroll={scrolled}
              >
                <div className="relative" style={{ width: `${shown.content.w}px`, height: `${shown.content.h}px` }}>
                  <div ref={holder} className="absolute" style={placed(shown.at)} data-scene-host="">
                    <div ref={screen} className="absolute inset-0">
                      <div
                        className={styles.window}
                        // nothing by itself: Chrome gives the pen's finger beside a button (the page's bar) to that
                        // button, unless what lies under it takes a click as well
                        onClick={facts.display.touch ? () => undefined : undefined}
                      >
                        <Lcd
                          widthPx={facts.display.w * scale}
                          heightPx={facts.display.h * scale}
                          dpr={(facts.display.w * scale) / shown.at.w}
                          dim={dimFactor(status.powered, status.display_light)}
                          at={{ left: 0, top: 0 }}
                          // at another size it lies on the glass's pixels as it is laid out
                          snap={fits}
                        />
                      </div>
                      {wordKeys.map(cap)}
                    </div>
                  </div>
                </div>
              </div>
              <StartLine at={display} />
              {layout.pads.length > 0 ? (
                <Pads
                  layout={layout}
                  down={layout.keys
                    .map((k) => ((k.look === "arm" || k.look === "centre") && isDown(k.key) ? "1" : "0"))
                    .join("")}
                  hands={hands}
                  acts={ui.acts}
                  face={face}
                />
              ) : null}
              {layout.keys.filter((k) => k.look !== "word" && k.look !== "arm" && k.look !== "centre").map(cap)}
            </div>
            {/* the layout's own keys: no keys of the phone, so they lie beside theirs */}
            {layout.swap !== null && layout.keysAt !== null ? (
              <PlaceKey
                at={layout.swap}
                to={layout.keysAt === "beside" ? "below" : "beside"}
                onClick={(to) => {
                  store.getState().putKeys(to);
                  ui.focusStage();
                }}
              />
            ) : null}
            {layout.swap === null || layout.keysAt !== null ? null : (
              <BoardKey
                at={layout.swap}
                to={letters ? "arrows" : "letters"}
                print={board}
                onClick={() => {
                  setLetters(!letters);
                  setPrograms(false);
                  ui.focusStage();
                }}
              />
            )}
            {layout.programs === null ? null : (
              <BoardKey
                at={layout.programs}
                to={programs ? "numbers" : "programs"}
                print={board}
                onClick={() => {
                  setPrograms(!programs);
                  ui.focusStage();
                }}
              />
            )}
          </HeldBox>
        </NoteStripContext>
        <StripSeen seen={noteSeen && notes.height > 0}>{notes.strip}</StripSeen>
        {choice.bare && !bars.shown && wayOut ? <WayOut esc={facts.leave.length > 0} /> : null}
        <MediaAccessDialog />
      </TapArea>
    </>
  );
}

/** The keys that a press of the layout's own ones has: the word on the key, and all of them in the tip and read out. */
const BOARDS = {
  letters: { word: "ABC 123", all: "Letters and numbers" },
  arrows: { word: "Arrows", all: "Arrows and programs" },
  programs: { word: "Programs", all: "Programs" },
  numbers: { word: "Numbers", all: "Numbers and signs" },
} as const;

/** Such a key's sign: a keyboard, in fine lines, and its size and weight. */
const BOARD_SIGN = {
  d:
    "M5 5.7H19a2.9 2.9 0 0 1 2.9 2.9V15.7a2.9 2.9 0 0 1-2.9 2.9H5a2.9 2.9 0 0 1-2.9-2.9V8.6A2.9 2.9 0 0 1 5 5.7" +
    "M6.6 10.2H6.61M10.2 10.2H10.21M13.8 10.2H13.81M17.4 10.2H17.41M8.1 14.4H15.9",
  size: 16,
  weight: 1.7,
};
/** How wide the widest of their words is, in its size; the size it has at most, and at least beside the sign; and the
 *  room between the two and at their ends, CSS pixels. */
const BOARD_WORD = { wide: 4.4, most: 11.5, least: 10.5, room: 12 };

/** How the keys of one layout that change it are printed: in one size, the narrowest's, and all with the sign beside the
 *  word, or over it where that has no room. */
function boardPrint(keys: readonly (Box | null)[], most: number): { size: number; over: boolean } {
  const w = Math.min(...keys.flatMap((at) => (at === null ? [] : [at.w])));
  const { wide, least, room } = BOARD_WORD;
  const fits = (across: number) => Math.min(most, BOARD_WORD.most, across / wide);
  const beside = fits(w - BOARD_SIGN.size - room);
  return beside < least ? { size: fits(w - room / 2), over: true } : { size: beside, over: false };
}

/** A key of the layout itself, which changes the keys: a key as those round it. That it is none of the phone's says the
 *  small sign by its word, in the accent. The word says where it leads. */
function BoardKey({
  at,
  to,
  print,
  onClick,
}: {
  at: Box;
  to: keyof typeof BOARDS;
  print: ReturnType<typeof boardPrint>;
  onClick: () => void;
}) {
  const { word, all } = BOARDS[to];
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          className={cn(styles.key, styles.ownKey)}
          style={{ ...placed(at), ...printSize(print.size) }}
          data-own=""
          data-swap={to}
          aria-label={all.includes(word) ? all : `${word}, ${all.toLowerCase()}`}
          onClick={onClick}
        >
          <span className={cn(styles.own, styles.sized, print.over ? styles.under : styles.beside)}>
            <span className={styles.ownSign} data-own-sign="">
              <SignLines {...BOARD_SIGN} />
            </span>
            {word}
          </span>
        </button>
      </TooltipTrigger>
      <TooltipContent side="top">{all}</TooltipContent>
    </Tooltip>
  );
}

/** The signs of the key that puts a phone's keys beside its display or in a row under it: the layout that comes. */
const PLACE_SIGNS: Readonly<Record<KeysAt, string>> = {
  below:
    "M5 4H19a2 2 0 0 1 2 2V13a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2" +
    "M3.4 19.6H6.2M10.6 19.6H13.4M17.8 19.6H20.6",
  beside:
    "M8.6 5.5H15.4a2 2 0 0 1 2 2V16.5a2 2 0 0 1-2 2H8.6a2 2 0 0 1-2-2V7.5a2 2 0 0 1 2-2" +
    "M2.6 5.7V7.9M2.6 10.9V13.1M2.6 16.1V18.3M21.4 5.7V7.9M21.4 10.9V13.1M21.4 16.1V18.3",
};

/** The layout's own key of a phone without a keyboard: its keys beside the display, or below it. It is at one place in
 *  both, and where it was is its own for as long as a second press takes. */
function PlaceKey({ at, to, onClick }: { at: Box; to: KeysAt; onClick: (to: KeysAt) => void }) {
  const { place, pressed, onPointerEnter, onPointerLeave } = usePressedPlace();
  return (
    // the pointer goes through its words: over the place that was pressed they took the second press
    <Tip tip={KEYS_AT[to]} side="top" through>
      <button
        type="button"
        className={cn(styles.key, styles.ownKey, styles.placeKey)}
        style={placed(at)}
        data-own=""
        data-keys-at={to}
        aria-label={KEYS_AT[to]}
        onPointerEnter={onPointerEnter}
        onPointerLeave={onPointerLeave}
        onClick={() => {
          pressed(at);
          onClick(to);
        }}
      >
        {place === null ? null : (
          <span
            className={styles.stillOwn}
            style={placed({ ...place, x: place.x - at.x, y: place.y - at.y })}
            data-still-own=""
          />
        )}
        <span className={cn(styles.own, styles.ownSign)} data-own-sign="">
          <SignLines d={PLACE_SIGNS[to]} size={24} weight={1.7} />
        </span>
      </button>
    </Tip>
  );
}

/** A key as it is read out: the name printed on it before what the key is, where the two differ. */
function saidOf(name: string, title: string): string {
  const line = keyInfo(name)?.line;
  return line === undefined || title.toLowerCase().includes(line.toLowerCase()) ? title : `${line} (${title})`;
}

/** One key at its place, drawn again only for a change of its own: the phone says something of itself many times a
 *  second, and every press is a change of the page. */
const Key = memo(function Key({
  k,
  down,
  hands,
  acts,
  face,
  facts,
  dpr,
  words,
  names,
  withChr,
  tip,
}: {
  k: CloseUpKey;
  down: boolean;
  hands: Hands;
  acts: PhoneActs;
  face: PhoneSession["face"];
  facts: CloseUpFacts;
  dpr: number;
  words: number;
  /** The keys' names are printed beside the signs that say nothing by themselves (`signsNamed`). */
  names: boolean;
  withChr: boolean;
  /** What a resting mouse is told of a key with a sign in place of its name; null: nothing. */
  tip: string | null;
}) {
  const name = face.names[k.key] ?? "";
  const title = keyTitle(name, face);
  const mark = ownMark(name, face);
  const b = shapeBox(k.shape);
  const cap = (
    <div
      className={styles.key}
      style={placed(b)}
      data-key={name}
      data-look={k.look}
      data-down={down ? "" : undefined}
      role="button"
      tabIndex={0}
      aria-label={saidOf(name, title)}
      aria-pressed={down}
      onKeyDown={tapByKey(hands, k.key)}
      {...holdHandlers(hands, acts, k.key, false)}
    >
      {k.look === "cap" ? (
        <KeyPrint
          name={name}
          title={face.titles?.[k.key] ?? title}
          size={facts.programs.includes(k.key) || facts.words.includes(k.key) ? words : b.h >= 60 ? 15 : 13}
          w={b.w}
          h={b.h}
          mark={mark}
          names={names}
          sign={facts.edges.includes(k.key) || facts.power.includes(k.key)}
          withChr={withChr}
        />
      ) : null}
      {k.look === "copy" && k.part !== undefined ? (
        <WordCopy part={k.part} display={facts.display} w={b.w} h={b.h} dpr={dpr} />
      ) : null}
    </div>
  );
  if (tip === null) return cap;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{cap}</TooltipTrigger>
      <TooltipContent side="top">{tip}</TooltipContent>
    </Tooltip>
  );
});

/** A box with round corners as path data. */
const rounded = ({ x, y, w, h }: Box, r: number): string => {
  const at = (n: number) => String(Math.round(n * 100) / 100);
  const arc = (dx: number, dy: number) => `a${at(r)} ${at(r)} 0 0 1 ${at(dx)} ${at(dy)}`;
  const [across, down] = [w - 2 * r, h - 2 * r];
  return (
    `M${at(x + r)} ${at(y)}h${at(across)}${arc(r, r)}v${at(down)}${arc(-r, r)}` +
    `h${at(-across)}${arc(-r, -r)}v${at(-down)}${arc(r, -r)}Z`
  );
};

/** What moves on the board (`at`) and beside it when its room changes: each key, the display's frame by the display in
 *  it (`screen`), and the pads' drawing, whose own box is the whole board, by the pads in it. */
function movingParts(at: HTMLElement | null, screen: HTMLElement | null): MovingPart[] {
  const all = [...(at?.children ?? []), ...(at?.parentElement?.children ?? [])];
  return all.flatMap((el): MovingPart[] => {
    if (el === at) return [];
    if (el instanceof HTMLElement) {
      const display = screen !== null && el.contains(screen);
      return [{ el, box: () => laidBoxOf(display ? screen : el), display }];
    }
    const pads = [...el.querySelectorAll("[data-pad]")];
    return el instanceof SVGElement && pads.length > 0
      ? [{ el, box: () => around(pads.map((x) => laidBoxOf(x))) }]
      : [];
  });
}

/** The box round these. */
function around(boxes: readonly DOMRect[]): DOMRect {
  const [left, top] = [Math.min(...boxes.map((b) => b.left)), Math.min(...boxes.map((b) => b.top))];
  return new DOMRect(
    left,
    top,
    Math.max(...boxes.map((b) => b.right)) - left,
    Math.max(...boxes.map((b) => b.bottom)) - top,
  );
}

/** The five-way keys: each one key, the arms' signs at its edges and its middle's word between them. Their parts are the
 *  keys. `down`: a sign for each of the layout's keys, 1 where a part is down (one word, so nothing is drawn again while
 *  it says the same). */
const Pads = memo(function Pads({
  layout,
  down,
  hands,
  acts,
  face,
}: {
  layout: CloseUpLayout;
  down: string;
  hands: Hands;
  acts: PhoneActs;
  face: PhoneSession["face"];
}) {
  const clip = useId();
  const { w, h, pads, keys } = layout;
  const parts = keys
    .map((k, i) => ({ ...k, down: down[i] === "1" }))
    .filter((k) => k.look === "arm" || k.look === "centre")
    .reverse();
  const middles = parts.flatMap(({ shape }) => ("rect" in shape ? [shape] : []));
  return (
    <svg className={styles.pad} width={w} height={h} viewBox={`0 0 ${String(w)} ${String(h)}`}>
      {/* the arms are lit up to the middle alone */}
      <clipPath id={clip}>
        <path
          clipRule="evenodd"
          d={[...pads.map((b) => rounded(b, CORNER)), ...middles.map((m) => rounded(m.rect, m.r?.[0] ?? 0))].join("")}
        />
      </clipPath>
      {pads.map((b) => (
        <path key={`${String(b.x)}-${String(b.y)}`} data-pad="" className={styles.cap} d={rounded(b, CORNER)} />
      ))}
      {parts.map((k) => {
        const name = face.names[k.key] ?? "";
        const s = k.shape;
        const d =
          "rect" in s ? rounded(s.rect, s.r?.[0] ?? 0) : "polygon" in s ? `M${s.polygon.map(String).join("L")}Z` : "";
        return (
          <path
            key={name}
            data-key={name}
            data-down={k.down ? "" : undefined}
            className={styles.arm}
            d={d}
            clipPath={k.look === "arm" ? `url(#${clip})` : undefined}
            role="button"
            aria-label={keyTitle(name, face)}
            aria-pressed={k.down}
            {...holdHandlers(hands, acts, k.key, false)}
          />
        );
      })}
      {parts.map(({ key, at, shape }) => {
        const b = shapeBox(shape);
        const name = face.names[key] ?? "";
        const own = pads.find((p) => contains({ rect: p }, b.x + b.w / 2, b.y + b.h / 2));
        if (own === undefined || at === undefined) return null;
        const short = Math.min(own.w, own.h);
        const [cx, cy] = [own.x + own.w / 2, own.y + own.h / 2];
        if (at === "centre")
          return b.w < 20 ? null : (
            <text
              key={name}
              className={styles.ok}
              x={cx}
              y={cy}
              dy="0.36em"
              fontSize={Math.min(17, Math.min(b.w, b.h) * 0.46)}
            >
              OK
            </text>
          );
        // the signs as far from the key's edges at every side
        // in a row's flat key each is in the middle of its part
        const flat = "polygon" in shape && shape.polygon.length === 4;
        const size = flat ? Math.min(20, short * 0.32) : Math.max(12, Math.min(22, short * 0.17));
        const off = Math.max(size * 0.7, short * 0.15);
        const x = flat ? b.x + b.w / 2 : at === "left" ? own.x + off : at === "right" ? own.x + own.w - off : cx;
        const y = flat ? cy : at === "up" ? own.y + off : at === "down" ? own.y + own.h - off : cy;
        return (
          <path
            key={name}
            className={styles.arrow}
            d={CHEVRON[at]}
            strokeWidth={(1.7 * 24) / size}
            transform={`translate(${String(x - size / 2)} ${String(y - size / 2)}) scale(${String(size / 24)})`}
          />
        );
      })}
    </svg>
  );
});
