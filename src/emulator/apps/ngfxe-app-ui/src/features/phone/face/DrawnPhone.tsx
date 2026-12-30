// SPDX-License-Identifier: MPL-2.0
// The Generic presenter's drawing of its item (`../../../model/skin/genericPresenter.ts` lays it out,
// `../../../model/skin/drawn.ts` gives its geometry): a bar phone of its era drawn round its display, flat, in outline,
// in the theme's `drawn-*` tokens: the body, the display in its frame, the earpiece and microphone, the keys beside the
// navigation disc, the keypad caps with figures, letters and signs, and the edge keys as bumps with a tooltip, whose signs
// and state the page's own buttons beside the case have (`../closeup/EdgePills.tsx`); a phone
// worked sideways with the keys beside its display, its keyboard under the fold (`../../../model/skin/drawnWide.ts`).
// Monochrome, no gradient, bevel, gloss or shadow, small corners, so the screen is the brightest thing on the stage.
// Every key the phone has (on one that opens, the keys its pose reaches) and no other, each where the list of keys or
// its phone puts it (`../../../model/skin/keys.ts`), drawn by its place and its sign, never by its name. No maker's
// artwork; a Generic skin's palette colours its own phone.
//
// One shape per key: each key's outline is what the pointer takes (`.cap`, filled, the key's events), the presenter's
// places the same shapes, so what a person sees is what they press. Its line is drawn crisp on whole device pixels
// (`./crisp.ts`, at most half a device pixel off) in the theme's outline weight (`--drawn-stroke`), with the theme's
// hover, pressed and focus states.
//
// Keyboard focus: an accent ring outside the body while the stage has focus from a Tab (`useKeyboardFocus`), never
// after a click or tap or merely because the phone runs (the stage takes focus as the phone starts, which a browser may
// count as the keyboard's).
//
// The phone's lights on the phone itself: the keypad light lights the keys' print at its level (`shown`); the edges
// buzz while the vibra runs, where wanted (`./useVibraLook.ts`); the display's light dims the screen (the core's). Its
// earpiece stays still while it sounds (the status bar's sound sign says so). Nothing is redrawn per frame. Signalling
// side lights get a soft bar each (`../stage/EdgeLights.tsx`).
//
// The canvas is drawn where the scene places the main display; a pose showing another display alone (a clamshell's,
// closed) shows that one's (`./SubScreen.tsx`).

import { memo, useEffect, useMemo, useRef, useSyncExternalStore, type CSSProperties, type RefObject } from "react";

import { Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { onTokens, tokenPx } from "@ngfxe/ui-kit/tokens";
import type { Face, KeyMark } from "../../../core/types";
import { useApp } from "../../../store/context";
import { bodyPath, shapePath, boundsOf, type DrawnKey, type DrawnLayout } from "../../../model/skin/drawn";
import { drawnRound, genericLayout } from "../../../model/skin/genericPresenter";
import { seenDisplay } from "../../../model/skin/layout";
import { asteriskPath } from "../../../model/skin/asterisk";
import { HANDSET, handsetPlace } from "../../../model/skin/handset";
import { keyTip } from "../../../model/skin/keycaps";
import { keyInfo, keyName, keyTitle, navPart, ownMark, tipSide } from "../../../model/skin/keys";
import { drawnVars } from "../../../model/skin/looks";
import { MARK_WEIGHT, markPlace } from "../../../model/skin/marks";
import type { ItemProps } from "../../../model/skin/presenter";
import { dimFactor } from "../../../model/status/status";
import { EdgeLights } from "../stage/EdgeLights";
import { shown } from "../../../model/lights/lights";
import { EDGE } from "../closeup/EdgePills";
import { holdHandlers, isShownDown, usePhoneUi, type PhoneUi } from "../PhoneUi";
import { crispBox, crispShape, gridOf, snap, type Grid } from "./crisp";
import { Lcd, roundOf } from "./Lcd";
import { SubScreen } from "./SubScreen";
import styles from "./Face.module.css";
import { useVibraLook } from "./useVibraLook";
import { roundHundredths } from "../../../shared/lib/round";

const n = roundHundredths;

/** The theme's outline weight, CSS pixels (read again when the theme changes). */
const strokeCss = () => tokenPx("--drawn-stroke");

/** The arms' directions, radians. */
const TURN = { up: -Math.PI / 2, right: 0, down: Math.PI / 2, left: Math.PI } as const;

/** A keypad cap's height, in the drawn phone's unit: a taller key's print is no larger. */
const CAP = 10.6;

/** What is printed on a key: an arm's chevron; the key's sign; else its figure and letters. Nothing on the middle of the
 *  navigation key's disc and on an edge. */
function Glyph({
  k,
  name,
  title,
  own,
  u,
  nav,
}: {
  k: DrawnKey;
  name: string;
  /** Its name for people: printed on a key the list of keys has nothing to print on. */
  title: string;
  /** The phone's own sign on it. */
  own: KeyMark | undefined;
  u: number;
  nav: DrawnLayout["nav"];
}) {
  const { place } = k;
  if (place.on === "edge") return null;
  const part = navPart(place);
  if (part !== undefined && nav) {
    if (part === "centre") return null;
    // a chevron two thirds of the way out, or the phone's own sign
    const a = TURN[part];
    if (own !== undefined) {
      const { d, transform } = markPlace(
        own,
        nav.cx + Math.cos(a) * nav.r * 0.66,
        nav.cy + Math.sin(a) * nav.r * 0.66,
        u,
      );
      return <path className={styles.mark} d={d} transform={transform} />;
    }
    return (
      <Chevron
        x={nav.cx + Math.cos(a) * nav.r * 0.66}
        y={nav.cy + Math.sin(a) * nav.r * 0.66}
        dir={part}
        s={1.5 * u}
        w={Math.max(1, 0.35 * u)}
      />
    );
  }
  const b = boundsOf(k.shape);
  // the wings' prints sit towards the body's side, clear of the disc
  const out = place.on === "beside" && nav ? (place.side === "left" ? -1.6 : 1.6) : 0;
  const cx = b.x + b.w / 2 + out * u;
  const cy = b.y + b.h / 2;
  const info = keyInfo(name);
  const mark = own ?? info?.mark;
  if (mark === "bar") {
    // a line of the chevrons' weight on whole pixels: its long edges crisp at every scale
    const w = Math.round(7 * u);
    const h = Math.max(1, Math.round(0.35 * u));
    return <rect className={styles.mark} x={Math.round(cx - w / 2)} y={Math.round(cy - h / 2)} width={w} height={h} />;
  }
  // an arrow with a cap to itself: larger than on an arm
  if (mark === "up" || mark === "right" || mark === "down" || mark === "left")
    return <Chevron x={cx} y={cy} dir={mark} s={2 * u} w={Math.max(1, 0.4 * u)} />;
  if (mark === "call" || mark === "end") {
    // the receiver (`../../../model/skin/handset.ts`): lifted on Send, in its cradle on End
    const lifted = mark === "call";
    return (
      <g
        className={lifted ? styles.handsetSend : styles.handsetEnd}
        transform={handsetPlace(lifted, cx, cy, u).transform}
      >
        <path d={HANDSET} />
      </g>
    );
  }
  if (mark !== undefined) {
    const { d, transform, filled } = markPlace(mark, cx, cy, u);
    if (filled) return <path className={styles.mark} d={d} transform={transform} />;
    return <path className={styles.chevron} style={{ strokeWidth: MARK_WEIGHT }} d={d} transform={transform} />;
  }
  const h = Math.min(b.h, CAP * u);
  const big = Math.max(11, h * 0.5);
  const small = Math.max(9, h * 0.32);
  const figure = info !== undefined && info.label !== "" ? info.label : title;
  const sub = info?.sub ?? "";
  // the asterisk drawn (`../../../model/skin/asterisk.ts`): a font's is small and high, and a larger one overflows
  // the key; as tall as the figures, at their middle, its sign beside it on their letters' line, the two centred as a
  // figure and its letters are: a sign's width and a space's, in shares of the sizes (a font's, near enough)
  if (figure === "*") {
    const r = big * 0.33;
    const sign = sub === "" ? 0 : small * 0.6;
    const room = sub === "" ? 0 : big * 0.26 + h * 0.04;
    return (
      <>
        <path className={styles.figure} d={asteriskPath(cx - (room + sign) / 2, cy, r, Math.max(1.2, big * 0.105))} />
        {sub !== "" ? (
          <text
            className={styles.letters}
            x={n(cx + r + room / 2)}
            y={n(cy + big * 0.36)}
            fontSize={n(small)}
            textAnchor="middle"
          >
            {sub}
          </text>
        ) : null}
      </>
    );
  }
  // words are as large as the letters, and smaller where the key is too narrow for them (0.6 of the size a letter)
  const size = figure.length > 1 ? Math.min(small, (b.w * 0.86) / (figure.length * 0.6)) : big;
  // a keyboard's key with more signs than its own: its own at the left, the one typed with Shift over the one typed with
  // Chr at the right; its own alone where the key is too low for two lines
  if (info?.signs !== undefined && b.h >= 2.3 * small) {
    const { shift, chr } = info.signs;
    const at = (x: number, y: number, sign: string, px: number, look: string | undefined) => (
      <text className={look} x={n(b.x + b.w * x)} y={n(b.y + b.h * y + px * 0.36)} fontSize={n(px)} textAnchor="middle">
        {sign}
      </text>
    );
    return (
      <>
        {at(0.32, 0.5, figure, size, styles.figure)}
        {shift === undefined ? null : at(0.76, chr === undefined ? 0.5 : 0.3, shift, small, styles.letters)}
        {chr === undefined ? null : at(0.76, 0.72, chr, small, styles.letters)}
      </>
    );
  }
  return (
    <text className={styles.figure} x={n(cx)} y={n(cy + size * 0.36)} fontSize={n(size)} textAnchor="middle">
      <tspan>{figure}</tspan>
      {sub !== "" ? (
        <>
          {" "}
          <tspan className={styles.letters} dx={n(h * 0.04)} fontSize={n(small)}>
            {sub}
          </tspan>
        </>
      ) : null}
    </text>
  );
}

/** A chevron at `(x, y)` pointing `dir`, half-size `s`, its line `w` wide (growing with the phone, not a hairline). */
function Chevron({
  x,
  y,
  dir,
  s,
  w,
}: {
  x: number;
  y: number;
  dir: "up" | "down" | "left" | "right";
  s: number;
  w: number;
}) {
  const pts = {
    up: [
      [-1, 0.5],
      [0, -0.5],
      [1, 0.5],
    ],
    down: [
      [-1, -0.5],
      [0, 0.5],
      [1, -0.5],
    ],
    left: [
      [0.5, -1],
      [-0.5, 0],
      [0.5, 1],
    ],
    right: [
      [-0.5, -1],
      [0.5, 0],
      [-0.5, 1],
    ],
  }[dir];
  return (
    <polyline
      className={styles.chevron}
      style={{ strokeWidth: `${n(w)}px` }}
      points={pts.map(([px = 0, py = 0]) => `${n(x + px * s)},${n(y + py * s)}`).join(" ")}
    />
  );
}

/** One key: its cap (what the pointer takes), its outline and state fill drawn crisp along the same shape, and its
 *  print. A key of an edge is named in a tooltip with its shortcuts. Rendered again only when it goes down or up. */
const Key = memo(function Key({
  ui,
  face,
  k,
  u,
  nav,
  down,
  out,
  tip,
  grid,
}: {
  ui: PhoneUi;
  face: Face;
  k: DrawnKey;
  u: number;
  nav: DrawnLayout["nav"];
  down: boolean;
  /** The page has a button of its own for it beside the case, which shows its state. */
  out: boolean;
  tip: string | null;
  grid: Grid;
}) {
  const name = face.names[k.key] ?? "";
  const { place } = k;
  const part = navPart(place);
  const d = shapePath(k.shape);
  const line = shapePath(crispShape(k.shape, grid));
  const g = (
    <g
      className={styles.dkey}
      role="button"
      aria-label={keyName(name, face)}
      aria-pressed={down}
      data-key={name}
      data-on={part !== undefined && part !== "centre" ? "arm" : place.on}
      data-place={out ? EDGE : undefined}
      data-down={down && !out ? "" : undefined}
      data-own-place=""
      {...holdHandlers(ui.hands, ui, k.key, face.kinds[k.key] === "plug")}
    >
      <path className={styles.cap} d={d} />
      <path className={styles.dshade} d={line} />
      <g className={styles.print}>
        <Glyph k={k} name={name} title={keyTitle(name, face)} own={ownMark(name, face)} u={u} nav={nav} />
      </g>
    </g>
  );
  if (tip === null) return g;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{g}</TooltipTrigger>
      <TooltipContent side={tipSide(name, place) ?? "top"}>{tip}</TooltipContent>
    </Tooltip>
  );
});

/** The body and everything on it that never changes while the phone runs: drawn once per geometry. */
const Art = memo(function Art({ d, grid }: { d: DrawnLayout; grid: Grid }) {
  const { glass, earpiece: e, mic } = d;
  const body = crispBox(d.body, grid);
  const outline = bodyPath({ body, radius: d.radius });
  const frame = crispBox(glass, grid);
  return (
    <svg
      className={styles.art}
      width={d.box.w}
      height={d.box.h}
      viewBox={`0 0 ${n(d.box.w)} ${n(d.box.h)}`}
      aria-hidden="true"
    >
      <path className={styles.body} d={outline} data-drawn-fill="" data-own-place="" />
      {e === null ? null : (
        <rect
          className={styles.earpiece}
          x={n(e.cx - e.w / 2)}
          y={n(e.cy - e.h / 2)}
          width={n(e.w)}
          height={n(e.h)}
          rx={n(e.h / 2)}
          data-own-place=""
        />
      )}
      {d.fold === null ? null : (
        <path
          className={styles.fold}
          d={`M${n(body.x)} ${n(snap(d.fold, grid))}H${n(body.x + body.w)}`}
          data-own-place=""
        />
      )}
      <rect
        className={styles.glass}
        x={frame.x}
        y={frame.y}
        width={frame.w}
        height={frame.h}
        rx={n(Math.min(glass.r, frame.h / 2))}
        data-own-place=""
      />
      {mic === null ? null : (
        <circle className={styles.mic} cx={n(mic.cx)} cy={n(mic.cy)} r={n(mic.r)} data-own-place="" />
      )}
    </svg>
  );
});

/** The navigation key's disc: a cap of its own (its arms are keys over it), its middle a ring (the centre key, or a
 *  boss). */
const Disc = memo(function Disc({ d }: { d: DrawnLayout }) {
  const nav = d.nav;
  if (!nav) return null;
  return (
    <svg
      className={styles.art}
      width={d.box.w}
      height={d.box.h}
      viewBox={`0 0 ${n(d.box.w)} ${n(d.box.h)}`}
      aria-hidden="true"
    >
      <circle className={styles.disc} cx={n(nav.cx)} cy={n(nav.cy)} r={n(nav.r)} data-own-place="" />
      {nav.select ? null : (
        <circle className={styles.discBoss} cx={n(nav.cx)} cy={n(nav.cy)} r={n(nav.centre)} data-own-place="" />
      )}
    </svg>
  );
});

/** Marks `at` (the drawn phone) with `data-keyboard-focus` while its stage has focus from a Tab: set when focus reaches
 *  the stage after a Tab, cleared when it leaves or a pointer comes down. Written on the element, no render. */
function useKeyboardFocus(at: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    const el = at.current;
    if (!el) return;
    let tabbed = false;
    let keys = false;
    const stage = () => el.parentElement?.closest<HTMLElement>("[tabindex]") ?? null;
    const mark = () => {
      el.toggleAttribute("data-keyboard-focus", keys && document.activeElement === stage());
    };
    const down = (e: KeyboardEvent) => {
      if (e.key === "Tab") tabbed = true;
    };
    const pointer = () => {
      tabbed = false;
      keys = false;
      mark();
    };
    const focusin = (e: FocusEvent) => {
      keys = tabbed && e.target === stage();
      mark();
    };
    document.addEventListener("keydown", down, true);
    document.addEventListener("pointerdown", pointer, true);
    document.addEventListener("focusin", focusin);
    document.addEventListener("focusout", mark);
    mark();
    return () => {
      document.removeEventListener("keydown", down, true);
      document.removeEventListener("pointerdown", pointer, true);
      document.removeEventListener("focusin", focusin);
      document.removeEventListener("focusout", mark);
    };
  }, [at]);
}

export function DrawnPhone({ presenter, scene, index, status }: ItemProps) {
  const { face } = presenter;
  const { scale, dpr, pose } = scene;
  const item = scene.items[index];
  const ui = usePhoneUi();
  const hub = useApp((s) => s.lights);
  const bindings = useApp((s) => s.keymap?.bindings);
  // laid out as the presenter laid out the scene, with the scene's (the theme's) corners, so what is drawn is what is
  // hit
  const corner = scene.corner ?? 1;
  const d = useMemo(() => genericLayout(face, pose, scale, dpr, corner), [face, pose, scale, dpr, corner]);
  // the outline's weight in device pixels, the theme's (read again when the theme changes)
  const stroke = useSyncExternalStore(onTokens, strokeCss, () => 1);
  const grid = useMemo(() => gridOf(stroke, dpr), [stroke, dpr]);
  const display = seenDisplay(face, pose);
  const exact = item?.screens.find((s) => s.display === 0)?.exact ?? null;
  const other = display === null || display === 0 ? undefined : face.displays[display];
  const sub = other === undefined || display === null ? undefined : { ...other, index: display };
  const lit = status.powered ? Math.min(100, Math.max(0, status.keypad_light)) : 0;
  // the keypad's level as its light shows it (`shown`)
  const glow = shown(lit / 100);
  const style = {
    width: `${d.box.w}px`,
    height: `${d.box.h}px`,
    ...drawnVars(presenter.skin),
    "--drawn-line-width": `${grid.width / grid.dpr}px`,
    "--lit": `${Math.round(glow * 1000) / 10}%`,
    "--lit-level": String(Math.round(glow * 1000) / 1000),
  } as CSSProperties;
  const r = d.radius;
  // the keys on the body's left and right sides, round which the vibra echo steps (`./vibraEdge.ts`'s `sidePieces`)
  const sideKeys = useMemo(
    () =>
      JSON.stringify(
        d.keys.flatMap(({ place, shape }) =>
          place.on === "edge" && place.side !== "top" && "rect" in shape
            ? [{ side: place.side, ...shape.rect, r: shape.r ?? [0, 0, 0, 0] }]
            : [],
        ),
      ),
    [d],
  );
  const out = useMemo(
    () => new Set(item?.places.flatMap((p) => ("key" in p && p.pill !== undefined ? [p.key] : []))),
    [item],
  );
  const root = useRef<HTMLDivElement>(null);
  useKeyboardFocus(root);
  // the vibra look while its motor runs, where the person wants it (`./useVibraLook.ts`)
  useVibraLook(root, item !== undefined);
  if (!item) return null;
  return (
    <div ref={root} className={styles.drawn} style={style} data-lit={lit > 0 ? "" : undefined}>
      {/* the vibra look's anchor: the body's box and corners, which the look lays itself out along (never drawn) */}
      <div
        className={styles.drawnVibra}
        data-vibra-look=""
        data-side-keys={sideKeys}
        style={{
          left: `${d.body.x}px`,
          top: `${d.body.y}px`,
          width: `${d.body.w}px`,
          height: `${d.body.h}px`,
          borderRadius: `${r.top}px ${r.top}px ${r.bottom}px ${r.bottom}px`,
        }}
        aria-hidden="true"
      />
      <div
        className={styles.drawnShadow}
        data-drawn-body=""
        data-own-place=""
        style={{
          left: `${d.body.x}px`,
          top: `${d.body.y}px`,
          width: `${d.body.w}px`,
          height: `${d.body.h}px`,
          borderRadius: `${r.top}px ${r.top}px ${r.bottom}px ${r.bottom}px`,
        }}
        aria-hidden="true"
      />
      {/* the vibra look beneath the body (`./useVibraLook.ts`) */}
      <div className={styles.vibraEcho} data-vibra-echo="" aria-hidden="true" />
      <Art d={d} grid={grid} />
      {/* and over its casing (the rim's bands, where the stage leaves the echo no room outside) */}
      <div className={styles.vibraRim} data-vibra-rim="" aria-hidden="true" />
      <Disc d={d} />
      {/* the side lights under the keys: an edge key stands over its light */}
      <div
        className={styles.drawnLights}
        data-own-place=""
        style={{ left: `${d.body.x}px`, top: `${d.body.y}px`, width: `${d.body.w}px`, height: `${d.body.h}px` }}
      >
        <EdgeLights face={face} hub={hub} />
      </div>
      <svg
        className={styles.keys}
        width={d.box.w}
        height={d.box.h}
        viewBox={`0 0 ${n(d.box.w)} ${n(d.box.h)}`}
        role="group"
        aria-label="The phone's keys"
      >
        {d.keys.map((k) => {
          const name = face.names[k.key] ?? "";
          return (
            <Key
              key={k.key}
              ui={ui}
              face={face}
              k={k}
              u={d.u}
              nav={d.nav}
              down={isShownDown(ui, status, k.key, out.has(k.key) ? EDGE : undefined)}
              out={out.has(k.key)}
              tip={tipSide(name, k.place) === null ? null : keyTip(name, bindings?.[name] ?? [], face)}
              grid={grid}
            />
          );
        })}
      </svg>
      <div
        className={styles.drawnBody}
        style={{ left: `${d.body.x}px`, top: `${d.body.y}px`, width: `${d.body.w}px`, height: `${d.body.h}px` }}
      >
        {exact === null ? (
          sub === undefined ? null : (
            <SubScreen
              display={sub.index}
              id={sub.id}
              size={{ w: sub.w, h: sub.h }}
              box={{ ...d.screen, x: d.screen.x - d.body.x, y: d.screen.y - d.body.y }}
              rotate={0}
              dim={dimFactor(status.powered, status.display_light)}
            />
          )
        ) : (
          <Lcd
            widthPx={exact.w}
            heightPx={exact.h}
            dpr={dpr}
            dim={dimFactor(status.powered, status.display_light)}
            at={{ left: d.screen.x - d.body.x, top: d.screen.y - d.body.y }}
            round={roundOf(face, scale, drawnRound(face, scale), (d.pane?.r ?? 0) * dpr)}
          />
        )}
      </div>
    </div>
  );
}
