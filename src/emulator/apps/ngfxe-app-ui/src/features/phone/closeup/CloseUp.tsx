// SPDX-License-Identifier: MPL-2.0
// A phone held sideways, close up (`../../../model/skin/closeUp.ts` lays it out): in place of the stage with the whole
// phone (`../stage/StageArea.tsx`), its display as large as the page lets it be and its keys at a finger's size, drawn
// or on a picture of its keyboard, with the page's own controls among them where no bar has them.
//
// A finger, the mouse, the pen and a rocked five-way key find their keys by the same scene as on the whole phone
// (`../PhoneUi.tsx`), so a key pressed here is that key of the phone. The page's controls lie beside the element whose
// keys are the phone's.

import { memo, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";

import type { Hands } from "../../../model/input/latch";
import {
  closeUpLayout,
  closeUpScene,
  type CloseUpAsk,
  type CloseUpFacts,
  type CloseUpKey,
  type CloseUpLayout,
  type Tool,
} from "../../../model/skin/closeUp";
import { capOf } from "../../../model/skin/keycaps";
import { keyInfo, keyTitle } from "../../../model/skin/keys";
import type { Presenter } from "../../../model/skin/presenter";
import { shapeBox, type Box, type Scene, type Shape } from "../../../model/skin/scene";
import { reachOf, type Reach } from "../../../model/skin/touch";
import { nextMove } from "../../../model/skin/views";
import { dimFactor } from "../../../model/status/status";
import { type ToastRoom, useToastRoom } from "@ngfxe/ui-kit/components/sonner";
import { boxOf, pointOf } from "@ngfxe/ui-kit/frame";
import { useStageRoom } from "../../../shared/layout/room";
import { useApp, useAppStore } from "../../../store/context";
import type { PhoneSession } from "../../../store/store";
import { MediaAccessDialog } from "../dialogs/MediaAccessDialog";
import { Lcd } from "../face/Lcd";
import { MediaAskBar } from "../panels/MediaAskBar";
import { RestartBar } from "../panels/RestartBar";
import { holdHandlers, isShownDown, letGoAll, usePhoneUi, type PhoneActs, type useStageTouch } from "../PhoneUi";
import { CardOff, cardOffScreens, useCardOff } from "../stage/CardOff";
import { EmptyBattery } from "../stage/EmptyBattery";
import { sayShown } from "../stage/SceneView";
import { useDensity } from "../stage/SizeControl";
import { useTyping } from "../stage/StageArea";
import { BandsContext, useBandsVersion } from "../stage/toastBands";
import { OffNote } from "../stage/OffNote";
import { StorageNote, useStorageSilent } from "../stage/StorageNote";
import { TapArea } from "../stage/TapArea";
import styles from "./CloseUp.module.css";
import { FullNote } from "./FullNote";
import { CHEVRON, KeyPrint, together } from "./KeyPrint";
import { tapByKey } from "./keyboardTap";
import { KeyboardPicture } from "./KeyboardPicture";
import type { KeyboardPhoto } from "./photo";
import { PressedCopy } from "./PressedCopy";
import { ToolButton } from "./ToolButton";
import { TurnCover } from "./TurnCover";
import { TurnHint } from "./TurnHint";
import { UntouchedNote } from "./UntouchedNote";
import { useFullScreen } from "./useFullScreen";
import { useTurnHint } from "./useTurnHint";
import { useUntouched } from "./useUntouched";
import { WayOut } from "./WayOut";
import { WordCopy } from "./WordCopy";

/** What the view decides of a close up beside its room. */
export type CloseUpChoice = Omit<CloseUpAsk, "w" | "h" | "dpr" | "letters" | "photo" | "tools">;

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
  /** The page has no bar with the view's controls: they stand among the keys. */
  own: boolean;
  fingers: ReturnType<typeof useStageTouch>;
  area: RefObject<HTMLDivElement | null>;
  box: RefObject<HTMLDivElement | null>;
  onTouchAt: (at: { scene: Scene; reach: Reach }) => void;
  /** Brings the app's bars back over a full screen. */
  showBars: () => void;
}

/** The widest a notice is on a phone's window held sideways, CSS pixels. */
const TOAST = 300;
/** What a notice's lane keeps free at its sides (the kit's), and the width under which its words are laid closer. */
const LANE_INSET = 8;
const SLIM = 200;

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
  showBars,
}: CloseUpProps) {
  const store = useAppStore();
  const ui = usePhoneUi();
  const { face, status } = phone;
  const panelOpen = useApp((s) => s.menu.panelOpen);
  const sheetOver = useApp((s) => s.menu.at === "sheet" && s.menu.sheetOpen);
  const room = useStageRoom(panelOpen, area);
  const [letters, setLetters] = useState(false);
  const cardOff = useCardOff();
  const silent = useStorageSilent();
  const move = nextMove(phone);

  const opens = move !== null;
  const lettered = facts.cells.length > 0;
  const tools = useMemo<readonly Tool[]>(() => {
    if (!own) return [];
    return ["view", ...(opens ? (["lid"] as const) : []), "app", ...(lettered ? (["letters"] as const) : [])];
  }, [own, opens, lettered]);
  const layout = useMemo(
    () =>
      closeUpLayout(face, facts, {
        ...choice,
        w: room.width,
        h: room.height,
        dpr: room.dpr,
        letters,
        photo: photo?.photo ?? null,
        tools,
      }),
    [face, facts, choice, room, letters, photo, tools],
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
  const density = useDensity(room.dpr);
  const reach = useMemo(() => reachOf(density.perMm / Math.max(room.dpr, 1)), [density, room.dpr]);
  useEffect(() => {
    onTouchAt({ scene, reach });
  }, [onTouchAt, scene, reach]);
  useEffect(() => sayShown(presenter, scene), [presenter, scene]);

  // the keys leave with what holds them: no key stays down in the phone
  const latest = useRef(ui);
  useEffect(() => {
    latest.current = ui;
  });
  useEffect(
    () => () => {
      letGoAll(hands, latest.current);
    },
    [hands, facts, arrangement, letters],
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
  const bindings = useApp((s) => s.keymap?.bindings);
  /** On a computer, the key of its keyboard that a button with no print of its own is. */
  const typed = (key: number) => (choice.mouse ? (bindings?.[face.names[key] ?? ""]?.[0] ?? null) : null);
  // a word's button beside it is the same key
  const buttons = useMemo(() => new Set(layout.keys.filter((o) => o.look !== "word").map((o) => o.key)), [layout]);
  const cap = (k: CloseUpKey, i: number) => (
    <Key
      key={`${String(k.key)}-${k.look}-${String(i)}`}
      k={k}
      down={down(k.key)}
      typedBy={k.look === "button" ? typed(k.key) : null}
      twin={k.look === "word" && buttons.has(k.key)}
      hands={hands}
      acts={ui.acts}
      face={face}
      facts={facts}
      dpr={room.dpr}
      words={words}
    />
  );
  const pressed = ui.held.size > 0;
  const untouched = useUntouched(pressed);
  const full = useFullScreen(choice.bare, showBars);
  // what the page has to say: never over the display. On a phone's window over the page's own controls, else in the
  // band the bars keep for it (`../stage/toastBands.ts`)
  const bands = useContext(BandsContext);
  const bandsAt = useBandsVersion(bands);
  const [toasts, setToasts] = useState<ToastRoom | null>(null);
  useLayoutEffect(() => {
    const at = boxOf(area.current);
    if (at === undefined) return;
    const tools = layout.tools.map((t) => t.box);
    const [left, top] = [Math.min(...tools.map((b) => b.x)), Math.min(...tools.map((b) => b.y))];
    // the controls beside the display: no further than its edge, a column of small words
    const edge = layout.display.x + layout.display.w;
    const beside = left >= edge && top < layout.display.y + layout.display.h;
    const from = beside ? edge - LANE_INSET / 2 : Math.max(0, Math.min(left, at.width - TOAST));
    const width = Math.min(TOAST, at.width - from + (beside ? LANE_INSET / 2 : 0));
    setToasts(
      own && tools.length > 0
        ? {
            stage: {
              left: at.left + from,
              top: at.top + top - 4,
              width,
              height: Math.max(...tools.map((b) => b.y + b.h)) - top + 8,
            },
            clear: () => true,
            bar: null,
            slim: width < SLIM,
          }
        : {
            stage: { left: at.left, top: at.top, width: at.width, height: at.height },
            clear: () => false,
            bar: bands?.at("top")?.(choice.bare) ?? bands?.at("bottom")?.(choice.bare) ?? null,
            quiet: choice.bare,
          },
    );
  }, [area, layout, own, bands, bandsAt, choice.bare]);
  useToastRoom(toasts);
  const turnSaid = useTurnHint(pressed) && own;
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
                  const { x, y } = pointOf(e);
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
        {turnSaid ? <TurnCover /> : null}
        {full.out ? <WayOut at={display} /> : null}
        <div className={styles.hints} style={placed(display)}>
          {untouched.words ? <UntouchedNote worded={facts.words.length > 0} /> : null}
          {full.first ? <FullNote esc={facts.leave.length > 0} /> : null}
          {turnSaid ? (
            <TurnHint
              onUpright={() => {
                store.getState().setArrangement(phone.key, "upright");
              }}
            />
          ) : null}
        </div>
        {silent ? <StorageNote box={box} /> : <CardOff box={box} covered={sheetOver} />}
      </div>
      {layout.tools.map((t) => (
        <ToolButton
          key={t.id}
          id={t.id}
          box={t.box}
          letters={letters}
          move={move}
          onLetters={() => {
            setLetters(!letters);
            ui.focusStage();
          }}
          focus={ui.focusStage}
        />
      ))}
      <EmptyBattery box={box} covered={sheetOver} onPlugged={ui.focusStage} />
      <OffNote box={box} covered={sheetOver} onPressed={ui.focusStage} />
      <MediaAccessDialog />
      <div className="pointer-events-none absolute inset-x-2 top-2 z-(--z-raised) mx-auto flex max-w-md flex-col gap-2 *:pointer-events-auto">
        <RestartBar />
        <MediaAskBar />
      </div>
    </TapArea>
  );
}

/** A key as it is read out: the name printed on it before what the key is, where the two differ. */
function saidOf(name: string, title: string): string {
  const line = keyInfo(name)?.line;
  return line === undefined || title.toLowerCase().includes(line.toLowerCase()) ? title : `${line} (${title})`;
}

/** One key at its place, drawn again only for a change of its own: the phone says something of itself many times a
 *  second, and every press is a change of the page. `twin`: a word whose key stands beside it. */
const Key = memo(function Key({
  k,
  down,
  typedBy,
  twin,
  hands,
  acts,
  face,
  facts,
  dpr,
  words,
}: {
  k: CloseUpKey;
  down: boolean;
  typedBy: string | null;
  twin: boolean;
  hands: Hands;
  acts: PhoneActs;
  face: PhoneSession["face"];
  facts: CloseUpFacts;
  dpr: number;
  words: number;
}) {
  const name = face.names[k.key] ?? "";
  const title = keyTitle(name, face);
  const b = shapeBox(k.shape);
  return (
    <div
      className={styles.key}
      style={{ ...placed(b), ...clipOf(k.shape, b) }}
      data-key={name}
      data-look={k.look}
      data-down={down ? "" : undefined}
      {...(twin
        ? // the word and the button beside it are one key: the button alone is read out
          { "aria-hidden": true }
        : {
            role: "button",
            tabIndex: 0,
            "aria-label": saidOf(name, title),
            "aria-pressed": down,
            onKeyDown: tapByKey(hands, k.key),
          })}
      {...holdHandlers(hands, acts, k.key, false)}
    >
      {k.look === "cap" ? (
        <KeyPrint
          name={name}
          title={face.titles?.[k.key] ?? title}
          size={facts.programs.includes(k.key) ? words : b.h >= 60 ? 15 : 13}
          w={b.w}
          h={b.h}
        />
      ) : null}
      {typedBy === null ? null : <span className={styles.typed}>{capOf(typedBy).text}</span>}
      {k.look === "copy" && k.part !== undefined ? (
        <WordCopy part={k.part} display={facts.display} w={b.w} h={b.h} dpr={dpr} />
      ) : null}
    </div>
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
