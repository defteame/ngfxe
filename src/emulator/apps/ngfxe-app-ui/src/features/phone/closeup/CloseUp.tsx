// SPDX-License-Identifier: MPL-2.0
// A phone held sideways, close up (`../../../model/skin/closeUp.ts` lays it out): in place of the stage with the whole
// phone (`../stage/StageArea.tsx`), its display as large as the page lets it be and its keys at a finger's size, drawn
// or on a picture of its keyboard, with the page's own controls among them where no bar has them.
//
// A finger, the mouse, the pen and a rocked five-way key find their keys by the same scene as on the whole phone
// (`../PhoneUi.tsx`), so a key pressed here is that key of the phone. The page's controls lie beside the element whose
// keys are the phone's.

import { memo, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { KeyboardIcon } from "lucide-react";

import type { Hands } from "../../../model/input/latch";
import {
  closeUpLayout,
  closeUpScene,
  type CloseUpAsk,
  type CloseUpFacts,
  type CloseUpKey,
  type CloseUpLayout,
} from "../../../model/skin/closeUp";
import { keyTip } from "../../../model/skin/keycaps";
import { keyInfo, keyTitle, ownMark } from "../../../model/skin/keys";
import { CHEVRON } from "../../../model/skin/marks";
import type { Presenter } from "../../../model/skin/presenter";
import { contains, cornerBox, keysClear, shapeBox, type Box, type Scene, type Shape } from "../../../model/skin/scene";
import { reachOf, type Reach } from "../../../model/skin/touch";
import { dimFactor } from "../../../model/status/status";
import { type ToastRoom, useToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { cn } from "@ngfxe/ui-kit/utils";
import { boxOf, frameNow, laidPointOf, useLaid } from "@ngfxe/ui-kit/frame";
import { noteTabWide, TAB_REACH, useFloaters, useFloatProfile } from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import { bars, safeInsets, useStageRoom } from "../../../shared/layout/room";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { MediaAccessDialog } from "../dialogs/MediaAccessDialog";
import { Lcd } from "../face/Lcd";
import { holdHandlers, isShownDown, letGoAll, usePhoneUi, type PhoneActs, type useStageTouch } from "../PhoneUi";
import { useBarStowed } from "../shell/BarToggle";
import { BarsHandle } from "../stage/BarsHandle";
import { StartLine } from "../stage/StartLine";
import { CardOff, cardOffScreens, useCardOff } from "../stage/CardOff";
import { EmptyBattery } from "../stage/EmptyBattery";
import { sayShown } from "../stage/SceneView";
import { useDensity } from "../stage/SizeControl";
import { useTyping, type StageImmersive } from "../stage/StageArea";
import { BandsContext, useBandsVersion } from "../stage/toastBands";
import { lineOnPhone, useWhenQuiet } from "../stage/docks";
import { HeldBox, heldBox, heldRoom } from "../stage/held";
import { NoteStripContext, useNoteStrip } from "../stage/NoteStrip";
import { MediaNote } from "../stage/MediaNote";
import { OffNote } from "../stage/OffNote";
import { RestartNote } from "../stage/RestartNote";
import { SoundNote } from "../stage/SoundNote";
import { StorageNote, useStorageSilent } from "../stage/StorageNote";
import { TapArea } from "../stage/TapArea";
import styles from "./CloseUp.module.css";
import { KeyPrint, printSize, together } from "./KeyPrint";
import { tapByKey } from "./keyboardTap";
import { KeyboardPicture } from "./KeyboardPicture";
import type { KeyboardPhoto } from "./photo";
import { PressedCopy } from "./PressedCopy";
import { TurnHint } from "./TurnHint";
import { UntouchedNote } from "./UntouchedNote";
import { useFullScreen } from "./useFullScreen";
import { useUntouched } from "./useUntouched";
import { WayOut } from "./WayOut";
import { WordCopy } from "./WordCopy";

/** What the view decides of a close up beside its room. */
export type CloseUpChoice = Omit<
  CloseUpAsk,
  "w" | "h" | "dpr" | "letters" | "programs" | "copied" | "photo" | "ends" | "corner" | "foot" | "away"
>;

interface CloseUpProps {
  /** Where the keys go: the core, or what holds some of them down for the next one. */
  hands: Hands;
  latched: ReadonlySet<number>;
  /** Its Caps key, while its letters are capitals. */
  caps: number | null;
  phone: PhoneSession;
  presenter: Presenter;
  facts: CloseUpFacts;
  choice: CloseUpChoice;
  /** The picture of its keyboard, for the arrangement on it. */
  photo: KeyboardPhoto | null;
  /** A phone's window. */
  own: boolean;
  fingers: ReturnType<typeof useStageTouch>;
  area: RefObject<HTMLDivElement | null>;
  box: RefObject<HTMLDivElement | null>;
  onTouchAt: (at: { scene: Scene; reach: Reach }) => void;
  immersive: StageImmersive;
}

/** The widest a notice is on a phone's window held sideways, CSS pixels. */
const TOAST = 300;
/** The least height a notice has at the foot of such a window, CSS pixels. */
const FOOT = 56;
/** The corners of a key, CSS pixels (`.key`). */
const CORNER = 6;
/** What a close up keeps free at both ends where the bar is at neither, CSS pixels. */
const END = 6;

const placed = (b: Box) => ({ left: `${b.x}px`, top: `${b.y}px`, width: `${b.w}px`, height: `${b.h}px` });

/** A key's outline on the keyboard's picture as the clip of its box, by whose corners alone it would lie on its
 *  neighbours. */
const clipOf = (shape: Shape, b: Box) =>
  "polygon" in shape
    ? { clipPath: `polygon(${shape.polygon.map(([x, y]) => `${String(x - b.x)}px ${String(y - b.y)}px`).join(", ")})` }
    : {};

export function CloseUp({
  hands,
  latched,
  caps,
  phone,
  presenter,
  facts,
  choice,
  photo,
  own,
  fingers,
  area,
  box,
  onTouchAt,
  immersive,
}: CloseUpProps) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const { face, status } = phone;
  const panelOpen = useApp((s) => s.menu.panelOpen);
  const sheetOver = useApp((s) => s.menu.at === "sheet" && s.menu.sheetOpen);
  const whole = useStageRoom(panelOpen, area);
  // what is said of the phone has its strip at the stage's foot, the phone the rest, as it lies in it (`../stage/held.tsx`)
  const { turn: lies, foot } = useLaid();
  const stowed = useBarStowed();
  const notes = useNoteStrip(own && (stowed || immersive.away));
  // a note that needs none but where it would lie on a key or a display, and does: until it goes
  const [meets, setMeets] = useState(false);
  const gives = notes.gives === "all" || (notes.gives === "clear" && meets);
  const said = useWhenQuiet(area, gives ? notes.height : 0);
  const free = useMemo(() => ({ ...whole, height: Math.max(0, whole.height - said) }), [whole, said]);
  const room = useMemo(() => heldRoom(lies, free), [lies, free]);
  const [letters, setLetters] = useState(false);
  const [programs, setPrograms] = useState(false);
  const copied = useApp((s) => s.commandWords[phone.key] === true);
  const cardOff = useCardOff();
  const silent = useStorageSilent();
  const rail = useRail();
  // beside the bar the display goes up to it; with the bar hidden its tab has that end of the page, or the strip of its
  // height at the page's foot; in full screen also while the bar is back over the stage, so no key moves as it goes
  const { tab, handle } = useFloaters(useFloatProfile());
  const stowedTab = !own ? null : stowed ? tab : immersive.on ? handle : null;
  const atFoot = foot === "bottom" ? (stowedTab?.h ?? 0) : 0;
  const corner = useMemo(
    () => (stowedTab === null || foot === "bottom" ? null : heldBox(lies, free, cornerBox(free, stowedTab, rail))),
    [stowedTab, foot, lies, free, rail],
  );
  const ends = useMemo<CloseUpAsk["ends"]>(() => {
    if (!own || foot === "bottom") return [END, END];
    const [far, near] = [2, Math.max(2, stowedTab?.w ?? 0)];
    return foot === "right" ? [far, near] : [near, far];
  }, [own, foot, stowedTab]);
  // what the glass keeps for itself at the foot of a page on its side, where nothing is under the stage: all of it, and
  // how much of that lies under the stage's end, where the display goes on
  const [kept, setKept] = useState({ foot: 0, under: 0 });
  useLayoutEffect(() => {
    const at = boxOf(area.current);
    const foot = rail === null || lies !== 0 || at === undefined ? 0 : safeInsets().bottom;
    const past = foot === 0 || at === undefined ? 0 : frameNow().height - at.top - at.height;
    setKept({ foot: Math.max(0, foot - Math.max(0, past - foot)), under: Math.max(0, Math.min(foot, past)) });
  }, [area, whole, rail, lies]);
  const layout = useMemo(
    () =>
      closeUpLayout(face, facts, {
        ...choice,
        w: room.width,
        h: room.height - atFoot + kept.under,
        dpr: room.dpr,
        letters,
        programs,
        copied,
        photo: photo?.photo ?? null,
        ends,
        corner,
        foot: kept.foot,
        away: atFoot > 0 ? Math.max(0, bars().line - atFoot) : 0,
      }),
    [face, facts, choice, room, atFoot, letters, programs, copied, photo, ends, corner, kept],
  );

  // the canvas a whole number of times the display's own pixels, at least as large as it is shown: drawn smaller than
  // that it is filtered (`../face/Lcd.tsx`)
  const { display } = layout;
  const fit = Math.max(1, Math.ceil((display.w * room.dpr) / facts.display.w - 0.01));
  const { arrangement } = choice;
  useLayoutEffect(() => {
    store
      .getState()
      .placeScale({ fit, real: null, tall: room.height > room.width, pose: `close-up-${arrangement}` }, true);
  }, [store, fit, arrangement, room]);
  const scale = phone.scale;

  const scene = useMemo(() => closeUpScene(facts, layout, scale, room.dpr), [facts, layout, scale, room.dpr]);
  const line = heldBox(lies, free, { x: 0, y: free.height - notes.height, w: free.width, h: notes.height });
  const on = notes.height > 0 && notes.gives === "clear" && (meets || lineOnPhone(scene, room, line, false));
  if (on !== meets) setMeets(on);
  const density = useDensity(room.dpr);
  const reach = useMemo(() => reachOf(density.perMm / Math.max(room.dpr, 1)), [density, room.dpr]);
  useEffect(() => {
    onTouchAt({ scene, reach });
  }, [onTouchAt, scene, reach]);
  useEffect(() => sayShown(presenter, scene), [presenter, scene]);
  const tabClear = own && keysClear(scene, room, heldBox(lies, free, cornerBox(free, TAB_REACH, rail)));
  useEffect(() => {
    noteTabWide(tabClear);
  }, [tabClear]);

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
  const down = (key: number) => isShownDown(ui, status, key) || latched.has(key) || key === caps || ui.awaited === key;
  const chr = face.typing?.third;
  const withChr = chr !== undefined && down(chr);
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
      down={down(k.key)}
      hands={hands}
      acts={ui.acts}
      face={face}
      facts={facts}
      dpr={room.dpr}
      words={words}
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
  const untouched = useUntouched(face, pressed);
  const wayOut = useFullScreen(choice.bare, immersive.show);
  // what the page has to say: on a phone's page on its side over the keys under the display, on one that stands over the
  // bar, else in the band the bars keep for it (`../stage/toastBands.ts`)
  const bands = useContext(BandsContext);
  const bandsAt = useBandsVersion(bands);
  const [toasts, setToasts] = useState<ToastRoom | null>(null);
  useLayoutEffect(() => {
    const at = boxOf(area.current);
    if (at === undefined) return;
    // over the keys under the display; where they are at its sides, over the display's own foot
    const under = Math.min(layout.display.y + layout.display.h, at.height - FOOT);
    setToasts(
      rail !== null
        ? {
            stage: { left: at.left, top: at.top + under, width: Math.min(TOAST, at.width), height: at.height - under },
            clear: () => true,
            bar: null,
          }
        : {
            stage: { left: at.left, top: at.top, width: at.width, height: at.height },
            clear: () => own,
            bar: bands?.at("top")?.(choice.bare) ?? bands?.at("bottom")?.(choice.bare) ?? null,
            quiet: choice.bare,
          },
    );
  }, [area, layout, rail, own, bands, bandsAt, choice.bare]);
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
          <MediaNote covered={sheetOver} onPressed={ui.focusStage} />
          <RestartNote covered={sheetOver} onPressed={ui.focusStage} />
          <SoundNote quiet={immersive.on} />
          <TurnHint />
          <HeldBox turn={lies} room={free}>
            <div
              ref={box}
              className={`${styles.board ?? ""} ${cardOff === null ? "" : cardOffScreens}`}
              data-phone-keys=""
              data-lit={untouched.lit ? "" : undefined}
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
                className={styles.window}
                style={placed(display)}
                {...(facts.display.touch
                  ? {}
                  : {
                      onPointerDown: (e) => {
                        const { x, y } = laidPointOf(e);
                        if (ui.keyAt(x, y, 0, e.target) === null) untouched.tapped();
                      },
                    })}
              >
                <Lcd
                  widthPx={facts.display.w * scale}
                  heightPx={facts.display.h * scale}
                  dpr={(facts.display.w * scale) / display.w}
                  dim={dimFactor(status.powered, status.display_light)}
                  at={{ left: 0, top: 0 }}
                />
              </div>
              <StartLine at={display} />
              {layout.photo !== null && photo !== null ? <KeyboardPicture photo={photo} at={layout.photo} /> : null}
              {layout.pads.length > 0 ? (
                <Pads
                  layout={layout}
                  down={layout.keys
                    .map((k) => ((k.look === "arm" || k.look === "centre") && down(k.key) ? "1" : "0"))
                    .join("")}
                  hands={hands}
                  acts={ui.acts}
                  face={face}
                  round={facts.stick !== null}
                />
              ) : null}
              {layout.keys.filter((k) => k.look !== "arm" && k.look !== "centre").map(cap)}
              {layout.photo !== null && photo !== null ? (
                <PressedCopy layout={layout} photo={photo} at={layout.photo} held={ui.held} />
              ) : null}
              {untouched.words ? (
                <UntouchedNote at={display} display={facts.display} by={facts.words.length > 0 ? "words" : null} />
              ) : null}
            </div>
            {/* the layout's own keys: no keys of the phone, so they lie beside theirs */}
            {layout.swap === null ? null : (
              <BoardKey
                at={layout.swap}
                to={letters ? "arrows" : "letters"}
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
                onClick={() => {
                  setPrograms(!programs);
                  ui.focusStage();
                }}
              />
            )}
          </HeldBox>
        </NoteStripContext>
        {notes.strip}
        {choice.bare && immersive.away && wayOut ? <WayOut esc={facts.leave.length > 0} /> : null}
        {immersive.away || (own && immersive.on) ? (
          // there while the bar is back over it too, unseen: its place is measured before the keys need it
          <span className={cn("contents", !immersive.away && "invisible")} inert={!immersive.away}>
            <BarsHandle at={own ? "corner" : "middle"} unseen={immersive.unseen} show={immersive.show} />
          </span>
        ) : null}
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

/** Such a key's sign, the room between it and the word and at their ends, and the word's sizes, CSS pixels: a key too
 *  narrow for the least of them beside the sign has the word under it. */
const BOARD_SIGN = 16;
const BOARD_ROOM = 13;
const BOARD_WORD = { most: 12, least: 10.5 };
/** How wide the widest of the words is, in its size: one for all of them, so they are one size. */
const BOARD_WIDE = 4.4;

/** A key of the layout itself, which changes the keys: no key of the phone, so in the look of the page's bar, a sign and
 *  a word in a hairline, no cap. The word says where it leads. */
function BoardKey({ at, to, onClick }: { at: Box; to: keyof typeof BOARDS; onClick: () => void }) {
  const { word, all } = BOARDS[to];
  const fits = (w: number) => Math.min(BOARD_WORD.most, w / BOARD_WIDE);
  const beside = fits(at.w - BOARD_SIGN - BOARD_ROOM);
  const under = fits(at.w - BOARD_ROOM / 2);
  const over = beside < BOARD_WORD.least && at.h >= BOARD_SIGN + under + BOARD_ROOM / 2;
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          className={cn(styles.key, styles.ownKey)}
          style={{ ...placed(at), ...printSize(over ? under : beside) }}
          data-own=""
          data-swap={to}
          aria-label={all.includes(word) ? all : `${word}, ${all.toLowerCase()}`}
          onClick={onClick}
        >
          <span className={cn(styles.own, styles.sized, over ? styles.stacked : styles.beside)}>
            <KeyboardIcon size={BOARD_SIGN} strokeWidth={1.75} aria-hidden="true" />
            {word}
          </span>
        </button>
      </TooltipTrigger>
      <TooltipContent side="top">{all}</TooltipContent>
    </Tooltip>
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
      style={{ ...placed(b), ...clipOf(k.shape, b) }}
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

/** The five-way keys: each one key, the arms' signs at its edges and its middle's word between them. Their parts are the
 *  keys. `down`: a sign for each of the layout's keys, 1 where a part is down (one word, so nothing is drawn again while
 *  it says the same). */
const Pads = memo(function Pads({
  layout,
  down,
  hands,
  acts,
  face,
  round,
}: {
  layout: CloseUpLayout;
  down: string;
  hands: Hands;
  acts: PhoneActs;
  face: PhoneSession["face"];
  /** Round at its ends, for a stick. */
  round: boolean;
}) {
  const clip = useId();
  const corner = (b: Box) => (round ? Math.min(b.w, b.h) / 2 : CORNER);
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
          d={[...pads.map((b) => rounded(b, corner(b))), ...middles.map((m) => rounded(m.rect, m.r?.[0] ?? 0))].join(
            "",
          )}
        />
      </clipPath>
      {pads.map((b) => (
        <path key={`${String(b.x)}-${String(b.y)}`} data-pad="" className={styles.cap} d={rounded(b, corner(b))} />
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
        const size = Math.max(12, Math.min(22, short * 0.17));
        const off = Math.max(size * 0.7, short * 0.15);
        const x = at === "left" ? own.x + off : at === "right" ? own.x + own.w - off : cx;
        const y = at === "up" ? own.y + off : at === "down" ? own.y + own.h - off : cy;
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
