// SPDX-License-Identifier: MPL-2.0
// The phone's stage: the backdrop behind the phone, CSS on the theme's tokens (`globals.css`, `.stage`), laid out from
// the scene (`./stageGeometry.ts`: the floor and dither on the scene's box, the halo on its anchor item). Three
// settings, `<html data-stage>`: Minimal (the plain backdrop and the floor's shadow), Screen light (also a light behind
// the phone whose colours follow its screen, `../../../model/lights/ambient.ts`) and Phone lights (the same light
// thrown by the phone's signalling lights, `../../../model/lights/phoneLights.ts`, within the flash limits).
//
// The light is one subtle halo, an ellipse a little larger than the phone, its colour turning round it. It is written
// straight onto its elements, never by a React render, and only what changed: the level as one layer's opacity (which
// paints nothing), each zone's colour as a halo variable. A dark or unlit screen, or the phone off, leaves Minimal's
// stage.
//
// Under the gradients lies the dither (`../../../model/screen/dither.ts`), a device pixel per tile pixel (`--dppx`),
// shown DITHER_AFTER_MS after the stage: its first paint delayed the light's first screen reads at a phone's start (by
// a third of a second on a fresh profile). Decorative: hidden from assistive technology, no pointer events.
//
// Put on the stage's element: the light's strength and saturation (`../../../model/lights/stageLight.ts`, nothing at
// the defaults) and a developer's dither (`ditherSettings.ts`, `ditherTiles.ts`: its tiles made once when asked for).
// For judging the dither by eye (never kept): the dither exaggerated twenty times (`data-dither-gain`) and the banding
// test strip behind the phone (`.stage-strip`).
//
// The stage's box is the window's (`./stageGeometry.ts`'s `stageWindow`): laid over what the stage shows plus a margin,
// its layers clipped there and placed back by its offset (`--stage-ox`, `--stage-oy`), so no layer is larger than the
// view and its margin, however large the phone.

import { memo, useEffect, useLayoutEffect, useRef, type CSSProperties, type RefObject } from "react";

import { useApp } from "../../../store/context";
import { ditherGainOf, ditherInUse, stripShown } from "../../../store/store";
import type { Face } from "../../../core/types";
import { AmbientLight, canvasReader, colourOf, lit, ZONES, type Light } from "../../../model/lights/ambient";
import { STEADY_STEP_MS, Steady, type LightsHub } from "../../../model/lights/lights";
import { Follower } from "../../../model/lights/phoneLights";
import { isDefaultDither, type Dither } from "../../../model/screen/ditherSettings";
import { usePhoneUi } from "../PhoneUi";
import { holds, stageExtent, stageWindow, windowMargin, type Spot, type StageGeometry } from "./stageGeometry";
import { applyLight } from "../../../model/lights/stageLight";
import { drawHalo } from "./haloCanvas";
import { reducedMotionQuery } from "@ngfxe/ui-kit/env";

export interface StageProps {
  geometry: StageGeometry;
  /** Device pixels per CSS pixel (the dither's tile is sized in device pixels). */
  dpr: number;
  /** The screen's light, 0..1 (0: unlit, or the phone off). */
  screen: number;
  /** The machine is paused: its picture cannot change, so the Screen light reads nothing. */
  paused: boolean;
}

/** How long after the stage is shown its dither is, ms: the light is up by then. */
export const DITHER_AFTER_MS = 3000;

const px = (v: number) => `${Math.round(v * 10) / 10}px`;

/** The strip's own dither: a `.stage-dither` filling the strip. */
const STRIP_DITHER = { "--x": "50%", "--y": "50%", "--w": "100%", "--h": "100%" } as CSSProperties;

/** An item's floor with several items (`StageGeometry.floors`): its box's middle, width, height and where it stands,
 *  rounded as the scene's own floor. */
function floorOf(x: number, w: number, h: number, floor: number): CSSProperties {
  return { "--fx": px(x + w / 2), "--fw": px(w), "--fh": px(h), "--fy": px(floor) } as CSSProperties;
}

/** The layers, rendered again only when the scene's boxes change or the banding strip comes or goes. */
const Lights = memo(function Lights({
  at,
  w,
  h,
  ax,
  ay,
  aw,
  ah,
  sx,
  sy,
  floor,
  floors,
  dpr,
  strip,
}: {
  at: RefObject<HTMLDivElement | null>;
  w: number;
  h: number;
  ax: number;
  ay: number;
  aw: number;
  ah: number;
  sx: number;
  sy: number;
  floor: number;
  /** Each item's floor with several items, joined into one string so the memo compares it. */
  floors: string;
  dpr: number;
  strip: boolean;
}) {
  // the scene's box, its anchor item's, the anchor's screen centre, where the scene stands
  const style = {
    "--pw": px(w),
    "--ph": px(h),
    "--ax": px(ax),
    "--ay": px(ay),
    "--aw": px(aw),
    "--ah": px(ah),
    "--sx": px(sx),
    "--sy": px(sy),
    "--floor": px(floor),
    "--dppx": String(dpr),
  } as CSSProperties;
  return (
    <div ref={at} className="stage" style={style} aria-hidden="true" data-stage-lights="">
      {/* the dither, under every gradient of the stage */}
      <div className="stage-dither" data-stage-dither="" />
      {/* the Screen light: one layer, its opacity the level, holding the halo whose variables are the zones' colours
          (its style is `painter`'s alone, so a render leaves it be) */}
      <div className="stage-ambient" data-stage-light="">
        <div className="stage-halo" data-stage-halo="">
          {/* the halo drawn and dithered on a canvas where the browser can (`./haloCanvas.ts`) */}
          <canvas className="stage-halo-canvas" data-stage-halo-canvas="" />
        </div>
      </div>
      {floors === "" ? (
        <div className="stage-floor" />
      ) : (
        floors.split(";").map((f) => {
          const [x = 0, w = 0, h = 0, at = 0] = f.split(",").map(Number);
          return <div key={f} className="stage-floor" data-item="" style={floorOf(x, w, h, at)} />;
        })
      )}
      {/* the banding test strip: over the other layers, under the phone */}
      {strip ? (
        <div className="stage-strip" data-stage-strip="">
          <div className="stage-dither" data-strip-dither="" style={STRIP_DITHER} />
          <div className="stage-strip-light" />
        </div>
      ) : null}
    </div>
  );
});

/** A painter of the light on stage `el`: the level as its layer's opacity, each zone's colour (`--c-top` …
 *  `--c-centre`) and lift (`--k-…`) on the halo, each written only when changed, and `data-lit` on the stage; `null`
 *  clears it all. */
function painter(el: HTMLElement): (l: Light | null) => void {
  const layer = el.querySelector<HTMLElement>("[data-stage-light]");
  const halo = el.querySelector<HTMLElement>("[data-stage-halo]");
  const written = new Map<string, string>();
  const set = (on: HTMLElement | null, property: string, value: string) => {
    if (written.get(property) === value) return;
    written.set(property, value);
    on?.style.setProperty(property, value);
  };
  return (l) => {
    if (l === null) {
      layer?.style.removeProperty("opacity");
      for (const z of ZONES) {
        halo?.style.removeProperty(`--c-${z}`);
        halo?.style.removeProperty(`--k-${z}`);
      }
      written.clear();
      delete el.dataset.lit;
      return;
    }
    set(layer, "opacity", String(l.level));
    for (const z of ZONES) {
      set(halo, `--c-${z}`, colourOf(l.zones[z]));
      set(halo, `--k-${z}`, String(l.zones[z].k));
    }
    if (lit(l) !== "lit" in el.dataset) {
      if (lit(l)) el.dataset.lit = "";
      else delete el.dataset.lit;
    }
  };
}

/** The Screen light on `at` while `on`, following the screen's canvas, its light and the pause
 *  (`../../../model/lights/ambient.ts`). */
function useAmbient(at: RefObject<HTMLDivElement | null>, on: boolean, light: number, paused: boolean): void {
  const { canvas } = usePhoneUi();
  const loop = useRef<AmbientLight | null>(null);
  const level = useRef(light);
  const held = useRef(paused);

  // the light and the pause as reported (before the loop's effect, which starts from them)
  useEffect(() => {
    level.current = light;
    loop.current?.setLight(light);
  }, [light]);
  useEffect(() => {
    held.current = paused;
    loop.current?.setPaused(paused);
  }, [paused]);

  useEffect(() => {
    const el = at.current;
    if (!on || !el) return;
    const motion = reducedMotionQuery();
    const paint = painter(el);
    const a = new AmbientLight(
      {
        read: canvasReader(canvas),
        show: paint,
        now: () => performance.now(),
        later: (f, ms) => {
          const t = setTimeout(f, ms);
          return () => {
            clearTimeout(t);
          };
        },
        hidden: () => document.hidden,
      },
      motion?.matches ?? false,
    );
    loop.current = a;
    a.setLight(level.current);
    a.setPaused(held.current);
    a.start();
    const shown = () => {
      a.wake();
    };
    const changed = (e: MediaQueryListEvent) => {
      a.setReduced(e.matches);
    };
    // a key or click: the screen is about to change, and the light sets off with it
    const nudge = () => {
      a.nudge();
    };
    const quiet = { capture: true, passive: true };
    document.addEventListener("visibilitychange", shown);
    motion?.addEventListener("change", changed);
    window.addEventListener("keydown", nudge, quiet);
    window.addEventListener("pointerdown", nudge, quiet);
    return () => {
      document.removeEventListener("visibilitychange", shown);
      motion?.removeEventListener("change", changed);
      window.removeEventListener("keydown", nudge, quiet);
      window.removeEventListener("pointerdown", nudge, quiet);
      a.stop();
      loop.current = null;
      paint(null);
    };
  }, [at, on, canvas]);
}

/** The Phone lights stage on `at` while `on` (`../../../model/lights/phoneLights.ts`): the same painter, lit by the
 *  face's signalling lights through the core's reports, within the flash limits. Nothing lit: Minimal's stage. It turns
 *  only from a report until the glow settles. */
function usePhoneLights(at: RefObject<HTMLDivElement | null>, on: boolean, face: Face | null, hub: LightsHub): void {
  useEffect(() => {
    const el = at.current;
    if (!on || !el || face === null) return;
    const paint = painter(el);
    const now = () => performance.now();
    const f = new Follower(
      {
        now,
        later: (fn, ms) => {
          const t = setTimeout(fn, ms);
          return () => {
            clearTimeout(t);
          };
        },
        show: paint,
        hidden: () => document.hidden,
      },
      face.lights,
    );
    const motion = reducedMotionQuery();
    let steady: Steady | null = null;
    let timer: ReturnType<typeof setInterval> | null = null;
    const still = (reduced: boolean) => {
      if (timer !== null) clearInterval(timer);
      timer = null;
      steady = null;
      if (!reduced) {
        f.report(hub.now, hub.mean, hub.now);
        return;
      }
      const s = new Steady();
      steady = s;
      s.take(now(), hub.mean);
      f.steady(s.levels(now(), face.lights.length));
      timer = setInterval(() => {
        f.steady(s.levels(now(), face.lights.length));
      }, STEADY_STEP_MS);
    };
    still(motion?.matches ?? false);
    const off = hub.listen((r) => {
      if (steady !== null) steady.take(now(), hub.mean);
      else if (r !== null) f.report(hub.peak, hub.mean, hub.now);
      else f.report(hub.now, hub.now, hub.now);
    });
    const changed = (e: MediaQueryListEvent) => {
      still(e.matches);
    };
    motion?.addEventListener("change", changed);
    return () => {
      off();
      motion?.removeEventListener("change", changed);
      if (timer !== null) clearInterval(timer);
      f.stop();
      paint(null);
    };
  }, [at, on, face, hub]);
}

/** The halo drawn on its own canvas on `at` while `on` (`./haloCanvas.ts`); the gradients' halo where it cannot be. */
function useHaloCanvas(at: RefObject<HTMLDivElement | null>, on: boolean): void {
  useEffect(() => {
    const el = at.current;
    const canvas = el?.querySelector<HTMLCanvasElement>("[data-stage-halo-canvas]");
    const halo = el?.querySelector<HTMLElement>("[data-stage-halo]");
    if (!on || !el || !canvas || !halo || typeof ResizeObserver !== "function") return;
    return drawHalo(el, canvas, halo) ?? undefined;
  }, [at, on]);
}

/** Marks a developer's dither on the stage: `data-dither` (its kind; `none` when nothing shows; unmarked for the
 *  default), its two pictures (`--stage-dither-plus`, `-minus`) and its gain (`data-dither-gain`, unmarked at 1). */
function markDither(
  el: HTMLElement,
  kind: string | null,
  tiles: { plus: string; minus: string } | null,
  gain = 1,
): void {
  if (kind === null) delete el.dataset.dither;
  else el.dataset.dither = kind;
  if (tiles === null || gain === 1) delete el.dataset.ditherGain;
  else el.dataset.ditherGain = String(gain);
  for (const name of ["plus", "minus"] as const) {
    if (tiles === null) el.style.removeProperty(`--stage-dither-${name}`);
    else el.style.setProperty(`--stage-dither-${name}`, `url("${tiles[name]}")`);
  }
}

/** A developer's dither on stage `at`, `gain` times stronger (*Exaggerate ×20*): its two tiles made
 *  (`../../../model/screen/ditherTiles.ts`, loaded then) and given to the sheet, the stage marked with its kind. Until
 *  they arrive, and for *none*, there is no dither at all, never the default's in its place. Not made in a phone's
 *  first moments, when the dither is not shown; the default makes nothing. */
function useDither(at: RefObject<HTMLDivElement | null>, dither: Dither, gain: number): void {
  useEffect(() => {
    const el = at.current;
    if (!el || (isDefaultDither(dither) && gain === 1)) return;
    markDither(el, "none", null);
    let live = true;
    const urls: string[] = [];
    const make = () => {
      void import("../../../model/screen/ditherTiles").then(({ ditherPngs }) => {
        if (!live || typeof URL.createObjectURL !== "function") return;
        const made = ditherPngs(dither.kind, dither.amount, gain);
        const url = (bytes: Uint8Array) => {
          const u = URL.createObjectURL(new Blob([bytes.slice().buffer], { type: "image/png" }));
          urls.push(u);
          return u;
        };
        markDither(el, dither.kind, { plus: url(made.plus), minus: url(made.minus) }, gain);
      });
    };
    const t =
      dither.kind === "none" || dither.amount <= 0
        ? null
        : setTimeout(make, "dithered" in el.dataset ? 0 : DITHER_AFTER_MS);
    return () => {
      live = false;
      if (t !== null) clearTimeout(t);
      markDither(el, null, null);
      for (const u of urls) URL.revokeObjectURL(u);
    };
  }, [at, dither, gain]);
}

/** Where `el` stands in `ancestor`'s content, CSS pixels, by layout alone (a transform such as a size's ease is
 *  ignored); null where `ancestor` is not one of its offset parents. */
function offsetIn(el: HTMLElement, ancestor: HTMLElement): { x: number; y: number } | null {
  let x = 0;
  let y = 0;
  let e: HTMLElement | null = el;
  while (e && e !== ancestor) {
    x += e.offsetLeft;
    y += e.offsetTop;
    e = e.offsetParent instanceof HTMLElement ? e.offsetParent : null;
  }
  return e === ancestor ? { x, y } : null;
}

/** Lays stage `el` (in phone box `box`, scroller `scroller`) over what the scroller shows: the window's box plus a
 *  margin, within its layers' reach (`reach`); placed again when the view or the phone's box resizes, and on a scroll
 *  once the view nears its edge (while half the margin still holds, nothing). Returns its undoing. */
function windowStage(el: HTMLElement, box: HTMLElement, scroller: HTMLElement, reach: Spot): () => void {
  let shown: Spot | null = null;
  const place = (force: boolean) => {
    const o = offsetIn(box, scroller);
    const vw = scroller.clientWidth;
    const vh = scroller.clientHeight;
    if (o === null || vw <= 0 || vh <= 0) return;
    const visible = { x: scroller.scrollLeft - o.x, y: scroller.scrollTop - o.y, w: vw, h: vh };
    const margin = windowMargin(Math.max(box.offsetWidth / vw, box.offsetHeight / vh));
    if (!force && shown !== null && holds(shown, stageWindow(visible, margin / 2, reach))) return;
    const r = stageWindow(visible, margin, reach) ?? { x: visible.x, y: visible.y, w: 0, h: 0 };
    shown = r;
    el.dataset.windowed = "";
    el.style.left = `${String(r.x)}px`;
    el.style.top = `${String(r.y)}px`;
    el.style.width = `${String(r.w)}px`;
    el.style.height = `${String(r.h)}px`;
    el.style.setProperty("--stage-ox", `${String(r.x)}px`);
    el.style.setProperty("--stage-oy", `${String(r.y)}px`);
  };
  place(true);
  const scrolled = () => {
    place(false);
  };
  const resized = () => {
    place(true);
  };
  scroller.addEventListener("scroll", scrolled, { passive: true });
  window.addEventListener("resize", resized);
  const ro = typeof ResizeObserver === "function" ? new ResizeObserver(resized) : undefined;
  ro?.observe(scroller);
  ro?.observe(box);
  return () => {
    scroller.removeEventListener("scroll", scrolled);
    window.removeEventListener("resize", resized);
    ro?.disconnect();
    delete el.dataset.windowed;
    for (const p of ["left", "top", "width", "height", "--stage-ox", "--stage-oy"]) el.style.removeProperty(p);
  };
}

/** The stage on `at` laid over what its scroller shows (`windowStage`), its layers' reach `extent`. */
function useStageWindow(at: RefObject<HTMLDivElement | null>, extent: Spot): void {
  const { x, y, w, h } = extent;
  useLayoutEffect(() => {
    const el = at.current;
    const box = el?.parentElement ?? null;
    const scroller = el?.closest<HTMLElement>("[data-phone-scroll]") ?? null;
    if (!el || !box || !scroller) return;
    return windowStage(el, box, scroller, { x, y, w, h });
  }, [at, x, y, w, h]);
}

/** The stage behind a scene of `geometry` (drawn first in the scene's box, so its layers stack below the phone and the
 *  dock). */
export function Stage({ geometry: g, dpr, screen, paused }: StageProps) {
  const at = useRef<HTMLDivElement>(null);
  const dynamic = useApp((s) => s.stage === "dynamic");
  const phoneLights = useApp((s) => s.stage === "lights");
  const face = useApp((s) => s.phone?.face ?? null);
  const hub = useApp((s) => s.lights);
  const light = useApp((s) => s.stageLight);
  const dither = useApp(ditherInUse);
  const gain = useApp(ditherGainOf);
  const strip = useApp(stripShown);
  useAmbient(at, dynamic, screen, paused);
  usePhoneLights(at, phoneLights, face, hub);
  useHaloCanvas(at, dynamic || phoneLights);
  // the light as kept, on this stage's element (a slider writes it there as it moves)
  useEffect(() => {
    if (at.current) applyLight(at.current, light);
  }, [light]);
  useDither(at, dither, gain);
  useStageWindow(at, stageExtent(g));
  // the dither a moment after the stage: marked on the element, no render
  useEffect(() => {
    const el = at.current;
    if (!el) return;
    const t = setTimeout(() => {
      el.dataset.dithered = "";
    }, DITHER_AFTER_MS);
    return () => {
      clearTimeout(t);
    };
  }, []);
  return (
    <Lights
      at={at}
      w={g.w}
      h={g.h}
      ax={g.anchor.x}
      ay={g.anchor.y}
      aw={g.anchor.w}
      ah={g.anchor.h}
      sx={g.screen.x}
      sy={g.screen.y}
      floor={g.floor}
      floors={g.floors.map((f) => `${f.x},${f.w},${f.h},${f.floor}`).join(";")}
      dpr={dpr}
      strip={strip}
    />
  );
}
