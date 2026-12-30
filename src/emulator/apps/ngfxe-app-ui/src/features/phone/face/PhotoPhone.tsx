// SPDX-License-Identifier: MPL-2.0
// The picture presenter's drawing of one scene item (`../../../model/skin/photoPresenter.ts` lays it out): the view's
// picture as an `<img>` (a photo, or an SVG drawing kept out of the page's document so it stays sharp at every size),
// resampled so the main display's area lands exactly on the screen's device pixels; the screen's canvas there; and the
// view's keys as hotspots, an SVG over the picture in picture pixels, each outline the crate's path
// (`../../../model/skin/outline.ts`), pressed and held like a drawn key. A picture that cannot load gives the look up
// for Generic where it is the phone's default view; another view is left out, and the page says so.
//
// With several views shown each is an item drawn here: another view of the main display is a copy of the screen's
// canvas (`./Lcd.tsx`'s `ScreenCopy`); another display (a fold's sub display) has its own drawing, or is marked not
// drawn where the core draws none (`./SubScreen.tsx`); a key placed in two views is pressed, held and shaded in both,
// and exposed to assistive technology once, in the first of them.
//
// A cutout (`docs/decisions.md#skin-cutouts`: ground and display transparent) floats on the stage with no card, a soft
// shadow following its silhouette (darkened and blurred once, beneath everything) and, while typing goes to the phone,
// a glow round it (`.photoGlow`). Where the picture is transparent at the display's centre the screen is drawn beneath
// it, the picture clipped off the screen's rectangle (the box laid on the device-pixel grid as a whole), so the screen
// stays pixel-exact however the picture is resampled; else the screen is over it. Only the screen's canvas changes per
// frame. A monochrome display's glass goes on round its cells to the edge of its window: its canvas, which holds that
// glass too, lies beneath a picture cut through there, the whole picture over it: the window's edge is clear of the
// cells, and the shade the frame throws on the glass is the picture's (`docs/formats/skin.md#shade`), left out with
// *Realistic LCD* off (`../../../model/skin/shade.ts`). Over another picture it shows as far as in the phone's window.
//
// Nothing of the picture is painted before it is whole and decoded: the picture, its silhouettes, its lights' blooms
// and glows and the keypad light come in together once their own image has decoded it (the screen and hotspots from the
// start). Painted earlier, an iPhone's WebKit showed the face near black until a pinch-zoom repainted the page.
//
// What the pointer takes is each outline exactly (its chord ring as the crate cut it; the contract's tap cases hold the
// presenter's answer equal): a key's hit area is its own shape, filled and unstroked, and what shades it is the same
// shape drawn (the highlight every skin shares, `Face.module.css`, `--hl-*`), never hit. A key of the phone's edge that
// the page has a button for beside the case (`../closeup/EdgePills.tsx`) keeps its outline as what is clicked, and the
// button shows its state; one without (seen from its own side, or on the front as the Nokia 2300's power key) is shaded
// as a face key is, with a tooltip naming the key and its shortcut.
//
// A view's moves (the edge of a lid, taken to change the pose) are drawn with the keys, shown under the
// pointer and named for the pose they lead to; a click shows that pose (`shownPose`) and its views.
//
// The view's lights glow over and beneath the picture (`../stage/ViewLights.tsx`): the machine's, and a fitted
// accessory's the machine never drives (the Fun Shell's strip, lit by the wave illustration,
// `../../../model/status/wave.ts`), each from its own hub. While the keypad light is on, the keys it lights glow a
// little in its colour (`../stage/KeypadLight.tsx`). A light that brings a picture of the phone lit is drawn by it
// instead, over the view's picture (`../stage/LitPictures.tsx`).

import { memo, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react";

import { Tooltip, TooltipContent, TooltipTrigger } from "@ngfxe/ui-kit/components/tooltip";
import { laidBoxOf } from "@ngfxe/ui-kit/frame";
import type { SkinCap, SkinOutline } from "../../../core/types";
import { useApp, useAppStore, useCore } from "../../../store/context";
import { keyTip } from "../../../model/skin/keycaps";
import { keyPlaces, keyTitle, tipSide } from "../../../model/skin/keys";
import { L, onItsSide } from "../../../model/skin/layout";
import { outlineExtent } from "../../../model/skin/outline";
import { KeysEnd } from "./KeysEnd";
import { Lcd, roundInPicture } from "./Lcd";
import { PastKeys } from "./PastKeys";
import { usePicture } from "./pictures";
import { ScreenCopy } from "./ScreenCopy";
import { SubScreen } from "./SubScreen";
import { KeypadLight } from "../stage/KeypadLight";
import { litKeypad, LitPictures, useLitLights } from "../stage/LitPictures";
import { ViewLights } from "../stage/ViewLights";
import { drawnFace } from "../../../model/status/wave";
import { packageTitle } from "../../../model/skin/looks";
import { screenOf } from "../../../model/skin/photoPresenter";
import { EDGE } from "../closeup/EdgePills";
import { holdHandlers, isShownDown, usePhoneUi, type PhoneUi } from "../PhoneUi";
import { exposedIn } from "../../../model/skin/scene";
import type { ItemProps } from "../../../model/skin/presenter";
import { dimFactor } from "../../../model/status/status";
import styles from "./Face.module.css";
import { useVibraLook } from "./useVibraLook";
import { type Laying, behindCut, clipOut, pictureBox } from "../../../model/skin/photoBox";
import { shadeMask } from "../../../model/skin/shade";
import { diag, diagNow } from "../../../shared/lib/diag";

/** How many times smaller than it is shown a picture's shadow is drawn. Its blur is 10 to 16 CSS pixels, so the picture
 *  stays the same to three levels of 255. */
const SHADOW_SMALL = 4;

/** The same of its typing glow, whose near blur is 1.5 CSS pixels: as small as leaves that blur two device pixels, so
 *  half as wide and as high on a phone's screen of three device pixels a CSS pixel, and as it is shown on a monitor. */
const glowSmall = (dpr: number) => Math.max(1, Math.floor((1.5 * dpr) / 2));

/** The style that lays `mask` (`shadeMask`) over the whole of a picture's box. */
function maskedBy(mask: string): CSSProperties {
  return {
    maskImage: mask,
    maskSize: "100% 100%",
    maskRepeat: "no-repeat",
    WebkitMaskImage: mask,
    WebkitMaskSize: "100% 100%",
    WebkitMaskRepeat: "no-repeat",
  };
}

/** An outline in picture pixels, the crate's path: what shades a key and what the pointer takes are the same shape. */
function Shape({ outline, className }: { outline: SkinOutline; className?: string | undefined }) {
  return <path className={className} d={outline.d} />;
}

/** How far a cap's highlight fades across the cut between two of its keys: the blur's deviation, CSS pixels. */
const CAP_FEATHER = 4;

/** A key's part of a shared cap (a rocker, a navigation key's directions, a soft key and call key on one piece): the
 *  cap's outline (its hole cut out) shades the key, its edge exactly where the picture shows one, masked by the page
 *  minus its other keys' outlines blurred (each carried a little past the cap's edge), so tint, edge and glow fade
 *  across each cut between keys instead of ending in a line. */
interface CapPart {
  cap: SkinCap;
  others: SkinOutline[];
  /** The blur's deviation, picture pixels (CAP_FEATHER CSS pixels at the picture's shown size). */
  feather: number;
  /** The narrowest gap between the cap's keys, picture pixels: each other key grows by half of it, so the gaps take no
   *  tint. */
  gap: number;
}

/** Each key of a view's caps and its `CapPart`, at `perCss` picture pixels per CSS pixel. */
function capParts(
  view: { keys: { key: number; outline: SkinOutline }[]; caps?: SkinCap[] } | null | undefined,
  perCss: number,
): Map<number, CapPart> {
  const out = new Map<number, CapPart>();
  for (const cap of view?.caps ?? []) {
    const keys = (view?.keys ?? []).filter((o) => cap.keys.includes(o.key));
    const gap = capGap(keys.map((k) => k.outline));
    for (const k of cap.keys) {
      out.set(k, {
        cap,
        others: keys.filter((o) => o.key !== k).map((o) => o.outline),
        feather: CAP_FEATHER * perCss,
        gap,
      });
    }
  }
  return out;
}

/** The narrowest gap between two keys of a cap, picture pixels (each chord ring point of one to the nearest chord of
 *  another). */
function capGap(outlines: SkinOutline[]): number {
  const rings = outlines.map((o) => o.chords);
  let best = Infinity;
  for (const [i, a] of rings.entries()) {
    for (const b of rings.slice(i + 1)) {
      for (const p of a) {
        for (const [j, q] of b.entries()) {
          const r = b[(j + 1) % b.length] ?? q;
          const [dx, dy] = [r[0] - q[0], r[1] - q[1]];
          const l = dx * dx + dy * dy;
          const t = l > 0 ? Math.max(0, Math.min(1, ((p[0] - q[0]) * dx + (p[1] - q[1]) * dy) / l)) : 0;
          best = Math.min(best, Math.hypot(p[0] - q[0] - t * dx, p[1] - q[1] - t * dy));
        }
      }
    }
  }
  return Number.isFinite(best) ? best : 0;
}

/** The shade of a cap's key: the cap's outline masked by the page less its other keys, blurred. */
function CapShade({ part }: { part: CapPart }) {
  // an id a `url(#…)` reference takes as it is (React's has colons)
  const id = `cap${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const box = useMemo(() => {
    const [x0, y0, x1, y1] = outlineExtent(part.cap.outline);
    const m = part.feather * 4 + 4;
    const x = x0 - m;
    const y = y0 - m;
    return { x, y, w: x1 + m - x, h: y1 + m - y };
  }, [part.cap.outline, part.feather]);
  const d = part.cap.hole ? `${part.cap.outline.d} ${part.cap.hole.d}` : part.cap.outline.d;
  return (
    <>
      <defs>
        <filter id={`${id}f`} x="-50%" y="-50%" width="200%" height="200%">
          <feGaussianBlur stdDeviation={part.feather} />
        </filter>
        <clipPath id={`${id}o`}>
          <path clipRule="evenodd" d={`M ${box.x} ${box.y} h ${box.w} v ${box.h} h ${-box.w} Z ${d}`} />
        </clipPath>
        {/* the others grown by half the gap, so the gaps stay untinted and the fade's middle is the cut's */}
        <mask id={`${id}m`} maskUnits="userSpaceOnUse" x={box.x} y={box.y} width={box.w} height={box.h}>
          <rect x={box.x} y={box.y} width={box.w} height={box.h} fill="white" />
          <g fill="black" filter={`url(#${id}f)`}>
            <g stroke="black" strokeWidth={part.gap + 1} strokeLinejoin="round">
              {part.others.map((o, i) => (
                <Shape key={i} outline={o} />
              ))}
            </g>
            {/* each other key carried past the cap's edge (outside the cap only), so the blur masks its stretch of edge
                wholly */}
            <g
              clipPath={`url(#${id}o)`}
              fill="none"
              stroke="black"
              strokeWidth={part.feather * 6}
              strokeLinejoin="round"
            >
              {part.others.map((o, i) => (
                <Shape key={i} outline={o} />
              ))}
            </g>
          </g>
        </mask>
      </defs>
      <path className={styles.shade} d={d} fillRule="evenodd" mask={`url(#${id}m)`} />
      <path className={styles.edge} d={d} fillRule="evenodd" mask={`url(#${id}m)`} />
    </>
  );
}

/** A key on the picture: its outline, pressed and held as a drawn key; one that most phones have on their edge (`tip`
 *  given) named in a tooltip; a cap's key shaded along its cap. Rendered again only when it goes down or up. */
const Hot = memo(function Hot({
  ui,
  index,
  name,
  title,
  plug,
  outline,
  down,
  out,
  tip,
  tipAt,
  hidden,
  part,
  place,
}: {
  ui: PhoneUi;
  index: number;
  name: string;
  /** Its name for people (`keyTitle` on the phone's face). */
  title: string;
  plug: boolean;
  outline: SkinOutline;
  down: boolean;
  /** The page has a button of its own for it beside the case (`../closeup/EdgePills.tsx`), which shows its state:
   *  nothing is marked on the picture. */
  out: boolean;
  tip: string | null;
  /** The side its tooltip is on; null: it has none. */
  tipAt: ReturnType<typeof tipSide>;
  /** Exposed in another view of the scene: hidden from assistive technology here. */
  hidden: boolean;
  /** Its part of a cap of several keys, if any. */
  part?: CapPart | undefined;
  /** Its place, where the key may stand at another too (`isShownDown`). */
  place: string | undefined;
}) {
  const hot = (
    <g
      className={styles.hot}
      role="button"
      aria-label={title}
      aria-pressed={down}
      aria-hidden={hidden ? true : undefined}
      data-key={name}
      data-place={place}
      data-down={down ? "" : undefined}
      {...holdHandlers(ui.hands, ui, index, plug)}
    >
      {out ? null : part ? (
        <CapShade part={part} />
      ) : (
        <>
          <Shape outline={outline} className={styles.shade} />
          <Shape outline={outline} className={styles.edge} />
        </>
      )}
      <Shape outline={outline} className={styles.hit} />
    </g>
  );
  if (tipAt === null) return hot;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{hot}</TooltipTrigger>
      <TooltipContent side={tipAt}>{tip}</TooltipContent>
    </Tooltip>
  );
});

/** Whether a loaded picture is transparent at a pixel (its display's centre). False where the page cannot read it back
 *  (no canvas: the screen then stays over the picture). */
export function transparentAt(img: HTMLImageElement, x: number, y: number): boolean {
  try {
    const c = document.createElement("canvas");
    c.width = 1;
    c.height = 1;
    const g = c.getContext("2d", { willReadFrequently: true });
    if (!g) return false;
    g.drawImage(img, Math.floor(x), Math.floor(y), 1, 1, 0, 0, 1, 1);
    return (g.getImageData(0, 0, 1, 1).data[3] ?? 255) < 128;
  } catch {
    return false;
  }
}

/** What a failure does before the item is laid out: nothing. */
function nothing(): void {
  // the item's own handler replaces it once laid out
}

export function PhotoPhone({ presenter, scene, index, status }: ItemProps) {
  const { face, skin } = presenter;
  const item = scene.items[index];
  const outKeys = useMemo(
    () => new Set(item?.places.flatMap((p) => ("key" in p && p.pill !== undefined ? [p.key] : []))),
    [item],
  );
  const view = skin?.views.find((v) => v.id === item?.view);
  const core = useCore();
  const store = useAppStore();
  const ui = usePhoneUi();
  const bindings = useApp((s) => s.keymap?.bindings);
  const hub = useApp((s) => s.lights);
  // a fitted accessory's lights the machine never drives: the app's, on the views that place them
  const wave = useApp((s) => s.wave);
  // the frame's shade on a monochrome display's glass goes with the rest of *Realistic LCD*
  const realistic = useApp((s) => s.phone?.options.realistic_lcd !== false);
  const shadeOff = useMemo(() => (view ? shadeMask(face, view, realistic) : null), [face, view, realistic]);
  const drawn = useMemo(() => drawnFace(face), [face]);
  const places = useMemo(() => keyPlaces(face), [face]);
  const box = useRef<HTMLDivElement>(null);
  // the picture's stage: the picture, its silhouette layers, the vibra look marked on it
  const stageBox = useRef<HTMLDivElement>(null);
  const keysEnd = useRef<HTMLSpanElement>(null);
  const img = useRef<HTMLImageElement>(null);
  const dpr = scene.dpr;
  // the picture's laying (device pixels) and the place in it of the display drawn exactly, where this item is the anchor:
  // the main one, or the one a communicator shows closed
  const laying: Laying | null = item?.picture ?? null;
  const exactScreen = item?.screens.find((s) => s.exact !== null);
  const exact = exactScreen?.exact ?? null;
  // a picture that cannot load: the default view gives the look up; another view is left out this session (read at the
  // failure, of this render's presenter and pose)
  const failed = useRef(nothing);
  useLayoutEffect(() => {
    failed.current = () => {
      diag.photo.push({ at: diagNow(), view: view?.id ?? "", event: "gave up" });
      const st = store.getState();
      if (view && !presenter.shown(scene.pose).includes(view.id)) {
        st.viewFailed(view.id, view.title);
        return;
      }
      st.photoFailed();
      st.showNotice({ text: "Picture not loaded: showing Generic", error: true });
    };
  });
  // the picture once whole and decoded (its URL): the rest of the picture comes in then (`./pictures.ts`)
  const shown = usePicture(skin, view, failed);
  // the picture found cut through at its display once loaded (its URL): the screen goes beneath it
  const [cutUrl, setCutUrl] = useState<string | null>(null);
  const beneath = shown !== null && cutUrl === shown;

  // the lights that bring a picture of the phone lit, and the view with the others, which glow
  const { lit, rest } = useLitLights(core, skin, view);

  // the box on the device-pixel grid by a relative offset (a layout move, not a transform: a transformed box is
  // composited apart from what it paints, and the screen's canvas would land a device pixel off the cut), so the screen
  // is crisp. With the display cut through, the picture is clipped off the screen by their own layout, never by a
  // measure (one taken while the phone moved left the cut and the screen apart)
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const lay = () => {
      el.style.left = "";
      el.style.top = "";
      const r = laidBoxOf(el);
      el.style.left = `${(Math.round(r.left * dpr) - r.left * dpr) / dpr}px`;
      el.style.top = `${(Math.round(r.top * dpr) - r.top * dpr) / dpr}px`;
    };
    lay();
    const stage = el.closest("[data-phone-scroll]");
    window.addEventListener("resize", lay);
    stage?.addEventListener("scroll", lay, { passive: true });
    const ro = typeof ResizeObserver === "function" ? new ResizeObserver(lay) : undefined;
    if (stage) ro?.observe(stage);
    return () => {
      window.removeEventListener("resize", lay);
      stage?.removeEventListener("scroll", lay);
      ro?.disconnect();
    };
  }, [shown, dpr, laying?.photoW, laying?.photoH, exact?.x, exact?.y]);

  // each cap key's part, kept while the view and the picture's size are (keys render only when they go down or up)
  const across = laying ? Math.round(((laying.src[2] - laying.src[0]) / Math.max(laying.photoW / dpr, 1)) * 100) : 100;
  const parts = useMemo(() => capParts(view, across / 100), [view, across]);
  // the vibra look while its motor runs, where the person wants it (`./useVibraLook.ts`): once the picture is there, for
  // it is laid along its edges, and laid once (a motor that runs before the picture has come would leave none)
  useVibraLook(stageBox, item !== undefined && view !== undefined && laying !== null && shown !== null);
  if (!item || !view || !rest || !laying) return null;
  const [x0, y0, x1, y1] = laying.src;
  const w = laying.photoW / dpr;
  const h = laying.photoH / dpr;
  const pic = pictureBox(view, laying, dpr);
  const [imgW, imgH, imgX, imgY] = [pic.w, pic.h, pic.x, pic.y];
  // the display the picture may be cut through at
  const own = screenOf(view, exactScreen?.display);
  const mainExact = exactScreen?.display === 0 ? exact : null;
  // a monochrome display's glass round its cells; beneath a picture cut through there, the whole of it under the picture
  const round = roundInPicture(face, scene.scale, beneath);
  const under = round !== null && beneath;
  // the picture left out of the glass it shades, where the canvas beneath shows it flat
  const unshaded = under && shadeOff !== null ? maskedBy(shadeOff) : null;
  // the picture clipped off a colour display where cut through there: the screen's place in the picture's box, both as
  // laid out
  const cut =
    beneath && !under && exact !== null
      ? clipOut(imgW, imgH, [(exact.x ?? 0) / dpr - imgX, (exact.y ?? 0) / dpr - imgY, exact.w / dpr, exact.h / dpr])
      : undefined;
  // behind the cut's edge, which is resampled and see-through, the picture again with its casing drawn in under the
  // screen's edge: the page showed there as a line round the screen, light in light mode
  const behind =
    beneath && exact !== null
      ? behindCut(
          [(exact.x ?? 0) / dpr, (exact.y ?? 0) / dpr, exact.w / dpr, exact.h / dpr],
          pic,
          imgW / view.size[0],
          dpr,
        )
      : null;
  const copies = item.screens.filter((s) => s.exact === null && s.display === 0);
  // the phone's other displays this view places (a fold's sub display, a communicator's cover): each its own drawing
  const others = item.screens.filter((s) => s.display !== 0);
  const lcd =
    mainExact === null ? null : (
      <Lcd
        widthPx={mainExact.w}
        heightPx={mainExact.h}
        dpr={dpr}
        dim={dimFactor(status.powered, status.display_light)}
        at={{ left: (mainExact.x ?? 0) / dpr, top: (mainExact.y ?? 0) / dpr }}
        snap={false}
        rotate={exactScreen?.rotate ?? 0}
        round={round}
        beneath={under}
        clear={beneath && !under}
      />
    );
  const mask = shown === null ? null : `url("${shown}")`;
  // the picture's silhouette in its place: its shadow and its glow drawn `small` times smaller and shown as much larger
  // (`Face.module.css`), as a browser holds several copies of what it filters at the size it is laid out at; the vibra
  // look's anchor as it is
  const silhouette = (small: number) =>
    ({
      left: `${L.cardPad}px`,
      top: `${L.cardPad}px`,
      width: `${w / small}px`,
      height: `${h / small}px`,
      backgroundImage: mask ?? undefined,
      backgroundSize: `${imgW / small}px ${imgH / small}px`,
      backgroundPosition: `${imgX / small}px ${imgY / small}px`,
      ...(small === 1 ? {} : { "--small": small }),
    }) as CSSProperties;
  // the picture's place in its box, and its lights' own over it: over the screen when the display is cut through, else
  // beneath it
  const place = {
    left: `${imgX}px`,
    top: `${imgY}px`,
    width: `${imgW}px`,
    height: `${imgH}px`,
    zIndex: beneath ? 1 : undefined,
  };
  return (
    <div ref={stageBox} className={styles.photoStage} style={{ padding: `${L.cardPad}px` }}>
      {mask === null
        ? null
        : (
            [
              [styles.photoShadow, SHADOW_SMALL],
              [styles.photoVibra, 1],
              [styles.photoGlow, glowSmall(dpr)],
            ] as const
          ).map(([layer, small]) => (
            <div
              key={layer}
              className={layer}
              data-vibra-look={layer === styles.photoVibra ? "" : undefined}
              aria-hidden="true"
              style={silhouette(small)}
            />
          ))}
      {shown === null ? null : (
        <>
          <ViewLights
            face={face}
            view={rest}
            hub={hub}
            layer="bloom"
            src={laying.src}
            width={w}
            height={h}
            at={{ left: L.cardPad, top: L.cardPad }}
          />
          <ViewLights
            face={drawn}
            view={rest}
            hub={wave}
            layer="bloom"
            src={laying.src}
            width={w}
            height={h}
            at={{ left: L.cardPad, top: L.cardPad }}
          />
        </>
      )}
      {/* the vibra look beneath the picture, over its lights' blooms (`./useVibraLook.ts`) */}
      <div className={styles.vibraEcho} data-vibra-echo="" aria-hidden="true" />
      <div
        ref={box}
        className={styles.photo}
        style={{ width: `${w}px`, height: `${h}px` }}
        data-cut={beneath ? "" : undefined}
      >
        {behind === null ? null : (
          <div
            className={styles.cutGround}
            aria-hidden="true"
            style={{
              left: `${behind.box.x}px`,
              top: `${behind.box.y}px`,
              width: `${behind.box.w}px`,
              height: `${behind.box.h}px`,
              backgroundImage: mask ?? undefined,
              backgroundSize: `${behind.picture.w}px ${behind.picture.h}px`,
              backgroundPosition: `${behind.picture.x}px ${behind.picture.y}px`,
            }}
          />
        )}
        {shown === null ? null : (
          <img
            ref={img}
            className={styles.photoImg}
            src={shown}
            alt={
              scene.items.length > 1
                ? `${presenter.skin ? packageTitle(presenter.skin) : ""} (${view.title.toLowerCase()})`
                : presenter.skin
                  ? packageTitle(presenter.skin)
                  : ""
            }
            draggable={false}
            // decoded with the frame that shows it at a new size, never a frame after
            decoding="sync"
            style={{ ...place, clipPath: cut, ...unshaded }}
            onLoad={(e) => {
              diag.photo.push({ at: diagNow(), view: view.id, event: "load" });
              if (!own) return;
              const [dx, dy, dw, dh] = own.rect;
              setCutUrl(transparentAt(e.currentTarget, dx + dw / 2, dy + dh / 2) ? shown : null);
            }}
            onError={() => {
              diag.photo.push({ at: diagNow(), view: view.id, event: "error" });
              failed.current();
            }}
          />
        )}
        {/* the vibra look's rim bands over the casing (where the stage leaves the echo no room outside): inside the
            picture's box after the picture, so they paint with it (a layer over the picture's box pushed the 3220's
            stage past its layer caps), never over the screen or keys */}
        <div className={styles.vibraRim} data-vibra-rim="" aria-hidden="true" />
        {lcd}
        {copies.map((c) => (
          <ScreenCopy
            key={`${c.box.x},${c.box.y}`}
            box={{
              x: c.box.x - item.body.x,
              y: c.box.y - item.body.y,
              w: c.box.w,
              h: c.box.h,
            }}
            rotate={c.rotate}
            dpr={dpr}
            dim={dimFactor(status.powered, status.display_light)}
            paused={status.paused}
            size={{ w: face.lcd_w, h: face.lcd_h }}
            round={roundInPicture(face, ((onItsSide(c.rotate) ? c.box.h : c.box.w) * dpr) / face.lcd_w, beneath)}
            beneath={under}
          />
        ))}
        {others.map((s) => {
          const d = face.displays[s.display];
          return d === undefined ? null : (
            <SubScreen
              key={`${String(s.display)}:${String(s.box.x)},${String(s.box.y)}`}
              display={s.display}
              id={d.id}
              size={{ w: d.w, h: d.h }}
              box={{ x: s.box.x - item.body.x, y: s.box.y - item.body.y, w: s.box.w, h: s.box.h }}
              rotate={s.rotate}
              dim={dimFactor(status.powered, status.display_light)}
            />
          );
        })}
        {shown === null ? null : (
          <>
            <LitPictures face={face} lit={lit} hub={hub} at={place} />
            <LitPictures face={drawn} lit={lit} hub={wave} at={place} />
            {litKeypad(face, lit) ? null : (
              <KeypadLight face={face} view={view} hub={hub} src={laying.src} width={w} height={h} />
            )}
            <ViewLights face={face} view={rest} hub={hub} layer="glow" src={laying.src} width={w} height={h} />
            <ViewLights face={drawn} view={rest} hub={wave} layer="glow" src={laying.src} width={w} height={h} />
          </>
        )}
        <PastKeys keys={view.keys.length} end={keysEnd} />
        <svg
          className={styles.hotspots}
          viewBox={`${x0} ${y0} ${x1 - x0} ${y1 - y0}`}
          preserveAspectRatio="none"
          width={w}
          height={h}
          aria-label={
            scene.items.length > 1
              ? `The phone's keys on its ${view.title.toLowerCase()}`
              : "The phone's keys on its picture"
          }
          role="group"
        >
          {view.keys.map((k) => {
            const name = face.names[k.key] ?? "";
            const out = outKeys.has(k.key);
            const tipAt = out ? null : tipSide(name, places[k.key]);
            const place = out ? EDGE : scene.items.length > 1 ? view.id : undefined;
            return (
              <Hot
                key={k.key}
                ui={ui}
                index={k.key}
                name={name}
                title={keyTitle(name, face)}
                plug={face.kinds[k.key] === "plug"}
                outline={k.outline}
                down={isShownDown(ui, status, k.key, place)}
                out={out}
                tip={tipAt === null ? null : keyTip(name, bindings?.[name] ?? [], face)}
                tipAt={tipAt}
                hidden={exposedIn(scene, k.key) !== index}
                part={parts.get(k.key)}
                place={place}
              />
            );
          })}
        </svg>
        <KeysEnd keys={view.keys.length} end={keysEnd} />
      </div>
    </div>
  );
}
