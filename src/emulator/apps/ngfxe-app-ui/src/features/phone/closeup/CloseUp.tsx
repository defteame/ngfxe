// SPDX-License-Identifier: MPL-2.0
// A phone held sideways, close up (`../../../model/skin/closeUp.ts` lays it out): in place of the stage with the whole
// phone (`../stage/StageArea.tsx`), its display as large as the page lets it be and its keys at a finger's size, drawn
// or on a picture of its keyboard, with the page's own controls among them where no bar has them.
//
// A finger, the mouse, the pen and a rocked five-way key find their keys by the same scene as on the whole phone
// (`../PhoneUi.tsx`), so a key pressed here is that key of the phone. The page's controls lie beside the element whose
// keys are the phone's.

import {
  memo,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type RefObject,
} from "react";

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
import { cornerBox, keysClear, shapeBox, type Box, type Scene, type Shape } from "../../../model/skin/scene";
import { reachOf, type Reach } from "../../../model/skin/touch";
import { dimFactor } from "../../../model/status/status";
import { type ToastRoom, useToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { boxOf, laidPointOf, useLaid } from "@ngfxe/ui-kit/frame";
import { noteTabWide, TAB_REACH, useFloaters, useFloatProfile } from "../../../shared/layout/occluders";
import { useRail } from "../../../shared/layout/rail";
import { useStageRoom } from "../../../shared/layout/room";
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
import { KeyPrint, together } from "./KeyPrint";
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
export type CloseUpChoice = Omit<CloseUpAsk, "w" | "h" | "dpr" | "letters" | "programs" | "photo" | "ends">;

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
  const cardOff = useCardOff();
  const silent = useStorageSilent();
  const rail = useRail();
  // beside the bar the display goes up to it; with the bar hidden its tab has that end of the page, or the strip of its
  // height at the page's foot
  const { tab, handle } = useFloaters(useFloatProfile());
  const stowedTab = !own ? null : stowed ? tab : immersive.away ? handle : null;
  const atFoot = foot === "bottom" ? (stowedTab?.h ?? 0) : 0;
  const ends = useMemo<CloseUpAsk["ends"]>(() => {
    if (!own || foot === "bottom") return [END, END];
    const [far, near] = [2, Math.max(2, stowedTab?.w ?? 0)];
    return foot === "right" ? [far, near] : [near, far];
  }, [own, foot, stowedTab]);
  const layout = useMemo(
    () =>
      closeUpLayout(face, facts, {
        ...choice,
        w: room.width,
        h: room.height - atFoot,
        dpr: room.dpr,
        letters,
        programs,
        photo: photo?.photo ?? null,
        ends,
      }),
    [face, facts, choice, room, atFoot, letters, programs, photo, ends],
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

  // the programs' names in one size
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
    const under = layout.display.y + layout.display.h;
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
    <TapArea
      lift={ui.lift}
      ref={area}
      className="relative min-w-0 flex-1 overflow-clip bg-stage"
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
            {layout.discs.length > 0 ? (
              <Discs
                layout={layout}
                down={layout.keys
                  .map((k) => ((k.look === "arm" || k.look === "centre") && down(k.key) ? "1" : "0"))
                  .join("")}
                hands={hands}
                acts={ui.acts}
                face={face}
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
            <OwnKey
              at={layout.swap}
              data-swap={letters ? "arrows" : "letters"}
              onClick={() => {
                setLetters(!letters);
                setPrograms(false);
                ui.focusStage();
              }}
            >
              {letters ? "Arrows" : "ABC 123"}
            </OwnKey>
          )}
          {layout.programs === null ? null : (
            <OwnKey
              at={layout.programs}
              data-swap="programs"
              data-down={programs ? "" : undefined}
              aria-pressed={programs}
              onClick={() => {
                setPrograms(!programs);
                ui.focusStage();
              }}
            >
              Programs
            </OwnKey>
          )}
        </HeldBox>
      </NoteStripContext>
      {notes.strip}
      {choice.bare && immersive.away && wayOut ? <WayOut esc={facts.leave.length > 0} /> : null}
      {immersive.away ? (
        <BarsHandle at={own ? "corner" : "middle"} unseen={immersive.unseen} show={immersive.show} />
      ) : null}
      <MediaAccessDialog />
    </TapArea>
  );
}

/** A key of the layout itself, in the look of the phone's. */
function OwnKey({ at, children, ...button }: { at: Box; children: string } & ComponentProps<"button">) {
  return (
    <button type="button" className={styles.key} style={placed(at)} data-look="cap" data-own="" {...button}>
      {children}
    </button>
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
          size={facts.programs.includes(k.key) ? words : b.h >= 60 ? 15 : 13}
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

/** The five-way keys, drawn as discs; their parts are the keys. `down`: a sign for each of the layout's keys, 1 where a
 *  part is down (one word, so nothing is drawn again while it says the same). */
const Discs = memo(function Discs({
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
  const { w, h, discs, keys } = layout;
  const parts = keys
    .map((k, i) => ({ ...k, down: down[i] === "1" }))
    .filter((k) => k.look === "arm" || k.look === "centre")
    .reverse();
  return (
    <svg className={styles.disc} width={w} height={h} viewBox={`0 0 ${String(w)} ${String(h)}`}>
      {discs.map((d) => (
        <circle key={`${String(d.cx)}-${String(d.cy)}`} cx={d.cx} cy={d.cy} r={d.r} />
      ))}
      {parts.map((k) => {
        const name = face.names[k.key] ?? "";
        const shared = {
          "data-key": name,
          "data-down": k.down ? "" : undefined,
          role: "button",
          "aria-label": keyTitle(name, face),
          "aria-pressed": k.down,
          ...holdHandlers(hands, acts, k.key, false),
        };
        const s = k.shape;
        if ("ellipse" in s) {
          const { x, y, w } = s.ellipse;
          return (
            <circle
              key={name}
              {...shared}
              className={`${styles.arm ?? ""} ${styles.centre ?? ""}`}
              cx={x + w / 2}
              cy={y + w / 2}
              r={w / 2}
            />
          );
        }
        if ("polygon" in s)
          return (
            <polygon
              key={name}
              {...shared}
              className={styles.arm}
              points={s.polygon.map((p) => p.map((n) => n.toFixed(1)).join(",")).join(" ")}
            />
          );
        return null;
      })}
      {layout.discs.map((d) => {
        const size = Math.max(11, d.r * 0.3);
        const out = (d.r + d.centre) / 2;
        return (
          <g key={`${String(d.cx)}-${String(d.cy)}`}>
            {(
              [
                ["up", 0, -out],
                ["down", 0, out],
                ["left", -out, 0],
                ["right", out, 0],
              ] as const
            ).map(([at, x, y]) => (
              <path
                key={at}
                className={styles.arrow}
                d={CHEVRON[at]}
                strokeWidth={(1.7 * 24) / size}
                transform={`translate(${String(d.cx + x - size / 2)} ${String(d.cy + y - size / 2)}) scale(${String(size / 24)})`}
              />
            ))}
            {d.centre > 10 ? (
              <text className={styles.ok} x={d.cx} y={d.cy + d.centre * 0.2} fontSize={Math.min(17, d.centre * 0.62)}>
                OK
              </text>
            ) : null}
          </g>
        );
      })}
    </svg>
  );
});
