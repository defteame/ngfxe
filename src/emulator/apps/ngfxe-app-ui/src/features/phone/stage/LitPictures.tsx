// SPDX-License-Identifier: MPL-2.0
// A view's lights that bring a picture (the skin's `lit`, `docs/formats/skin.md#lights`): the phone with that light on,
// of the view's picture's size, transparent where the light changes nothing. The view's picture shows the light off, and
// the light's own lies over it, below the hotspots, its opacity the light's level (`./useGlows.ts`: as played, or steady
// under `prefers-reduced-motion`; written, nothing rendered by React). Such a light draws no glow and no bloom, and the
// keypad's no dodge over the keys (`./KeypadLight.tsx`): what it lights is in its picture.
//
// A light's picture comes in once whole and decoded, after the view's; until then its light does not show. A light whose
// picture cannot load is drawn as one without (its glow).

import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";

import type { Core, Face, Skin, SkinView } from "../../../core/types";
import { membersOf, type LightsHub } from "../../../model/lights/lights";
import type { Place } from "../../../model/lights/places";
import styles from "../face/Face.module.css";
import { KEYPAD } from "./KeypadLight";
import { useGlows } from "./useGlows";

/** A light drawn by its picture: the light or group it names, and where its picture is once decoded (null until then). */
export interface LitLight {
  readonly light: string;
  readonly url: string | null;
}

/** A view's lights by how they are drawn. */
interface LitLights {
  /** Those drawn by their pictures. */
  readonly lit: readonly LitLight[];
  /** The view with the others alone, which glow; the view itself where no light brings a picture. */
  readonly rest: SkinView | undefined;
}

const NONE: readonly LitLight[] = [];
/** What is known of a view's lights' pictures: by its file, where it is, or null where it cannot load. */
type Known = ReadonlyMap<string, string | null>;
const NOTHING: Known = new Map();

/** The lights of `view` that bring a picture, each loaded and decoded, and the view with the others. */
export function useLitLights(core: Core, skin: Skin | null, view: SkinView | undefined): LitLights {
  const [got, setGot] = useState<{ of: SkinView | undefined; at: Known }>({ of: undefined, at: NOTHING });
  useEffect(() => {
    if (!skin || !view) return;
    let live = true;
    for (const { lit } of view.lights ?? []) {
      if (lit === undefined) continue;
      const found = (url: string | null) => {
        if (live) setGot((g) => ({ of: view, at: new Map(g.of === view ? g.at : NOTHING).set(lit.file, url) }));
      };
      core
        .skinUrl(skin, lit)
        .then(async (url) => {
          if (url !== null) {
            const probe = new Image();
            probe.src = url;
            await probe.decode();
          }
          found(url);
        })
        .catch(() => {
          found(null);
        });
    }
    return () => {
      live = false;
    };
  }, [core, skin, view]);
  const at = got.of === view ? got.at : NOTHING;
  return useMemo(() => {
    const lights = view?.lights ?? [];
    const own = lights.flatMap((l) => {
      const url = l.lit === undefined ? null : at.get(l.lit.file);
      return url === null ? [] : [{ of: l, url: url ?? null }];
    });
    if (view === undefined || own.length === 0) return { lit: NONE, rest: view };
    return {
      lit: own.map(({ of, url }) => ({ light: of.light, url })),
      rest: { ...view, lights: lights.filter((l) => !own.some((o) => o.of === l)) },
    };
  }, [view, at]);
}

/** Whether the face's keypad light is drawn by a picture: the picture shows the keys lit. */
export function litKeypad(face: Face, lit: readonly LitLight[]): boolean {
  const keypad = membersOf(face.lights, KEYPAD);
  return lit.some((l) => membersOf(face.lights, l.light).some((m) => keypad.includes(m)));
}

interface LitPicturesProps {
  face: Face;
  lit: readonly LitLight[];
  hub: LightsHub;
  /** The view's picture's place in its box, and its level there: these lie right over it, pixel on pixel. */
  at: Pick<CSSProperties, "left" | "top" | "width" | "height" | "zIndex">;
}

/** The pictures of the lights the face has, each at its light's level; nothing where no light brings one. */
export function LitPictures({ face, lit, hub, at }: LitPicturesProps) {
  const els = useRef<(HTMLImageElement | null)[]>([]);
  const drawn = useMemo(
    () =>
      lit.flatMap((l) => (l.url !== null && membersOf(face.lights, l.light).length > 0 ? [{ ...l, url: l.url }] : [])),
    [face, lit],
  );
  const places = useMemo<Place[]>(() => drawn.map((l) => ({ light: l.light })), [drawn]);
  useGlows(face, places, hub, (k, _, opacity) => {
    const el = els.current[k];
    const o = opacity.toFixed(3);
    if (el && el.style.opacity !== o) el.style.opacity = o;
  });
  return drawn.map((l, k) => (
    <img
      key={l.url}
      ref={(el) => {
        els.current[k] = el;
      }}
      className={styles.photoImg}
      src={l.url}
      alt=""
      aria-hidden="true"
      draggable={false}
      // as the view's picture: decoded with the frame that shows it at a new size
      decoding="sync"
      style={{ opacity: 0, ...at }}
      data-lit={l.light}
    />
  ));
}
