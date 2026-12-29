// SPDX-License-Identifier: MPL-2.0
// The phones that a phone's window shows as large as it can, for the tests: the Nokia 7710 and the Nokia 9500 by their
// built-in skins' places (where the assets are checked out) on the demo's faces like them, and how far each phone
// reaches in its pictures, which no test can read: the outermost of every `step` pixels.

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import type { Skin5Package } from "@ngfxe/core";

import { communicatorOf, faceSkinOf, wideOf } from "../core/mockDemos";
import type { Face } from "../core/types";
import { genericPresenter } from "../model/skin/genericPresenter";
import { photoPresenter } from "../model/skin/photoPresenter";
import type { Presenter } from "../model/skin/presenter";
import type { Silhouette } from "../model/skin/silhouette";
import { barFace } from "./skins";

const SKINS = join(import.meta.dirname, "..", "..", "..", "..", "..", "..", "modules", "ngfxe-assets", "skins");

interface Reach {
  readonly size: readonly [number, number];
  readonly step: number;
  /** As `Silhouette`'s, `-` for a row or a column with nothing of the phone. */
  readonly left: readonly string[];
  readonly right: readonly string[];
  readonly top: readonly string[];
}

/** By the skin's id and the view's. */
const REACHES: Readonly<Record<string, Reach>> = {
  "rm-12 front": {
    size: [2035, 1355],
    step: 32,
    left: [
      "- - - - 509 313 176 131 107 92 84 77 72 67 63 60 57 54 52 51 50 49 49 50 51 53 55 58 62 66 71 76 82",
      "88 96 105 126 182 - - - - -",
    ],
    right: [
      "- - - - 1380 1675 1829 1897 1925 1941 1952 1959 1965 1971 1975 1978 1981 1983 1985 1986 1987 1987",
      "1986 1985 1983 1981 1979 1975 1972 1968 1963 1958 1952 1946 1938 1925 1912 1866 - - - - -",
    ],
    top: [
      "- 476 311 259 233 217 208 201 196 191 186 181 177 173 164 159 156 153 152 150 149 148 146 145 143",
      "142 141 141 147 147 147 147 147 147 148 148 149 150 151 152 154 155 157 159 162 164 167 170 174 177",
      "181 185 190 195 200 207 214 222 233 249 282 354 603 -",
    ],
  },
  "ra-2 front@closed": {
    size: [894, 1992],
    step: 32,
    left: [
      "- - 136 118 118 117 116 109 105 104 104 104 104 104 105 105 105 105 110 115 115 115 115 115 115 115",
      "115 115 115 115 114 114 114 114 114 114 114 114 114 114 114 114 114 114 114 115 115 105 103 103 102",
      "102 102 102 102 106 114 116 117 117 124 - -",
    ],
    right: [
      "- - 711 796 800 802 804 805 806 807 808 808 809 809 810 811 811 812 813 813 814 815 815 816 817 818",
      "818 819 819 819 818 818 818 817 819 819 818 818 817 817 816 816 815 815 814 813 813 812 811 811 810",
      "809 808 807 806 806 805 804 803 802 749 - -",
    ],
    top: ["- - - 102 90 84 80 75 73 73 73 72 72 73 73 74 76 78 80 83 86 90 95 99 105 164 - -"],
  },
  "ra-2 front@open": {
    size: [2355, 1539],
    step: 37,
    left: [
      "- 362 130 123 117 111 105 100 96 92 89 86 84 83 82 81 81 81 82 84 87 89 93 83 76 72 69 67 67 67 67",
      "70 73 73 74 77 88 97 168 - - -",
    ],
    right: [
      "- 1992 2207 2216 2222 2228 2234 2239 2243 2247 2250 2253 2256 2258 2259 2259 2259 2258 2258 2256",
      "2254 2251 2253 2264 2272 2278 2282 2285 2285 2285 2286 2285 2284 2281 2279 2274 2268 2259 2204 - - -",
    ],
    top: [
      "- 952 224 95 90 89 86 81 76 73 70 69 68 67 66 65 64 63 62 61 61 60 60 59 58 58 58 57 57 57 57 57 57",
      "57 57 57 57 58 58 58 58 59 59 60 61 61 62 63 64 64 65 66 68 71 74 78 83 86 89 92 177 517 - -",
    ],
  },
};

const listed = (lines: readonly string[]) =>
  lines
    .join(" ")
    .split(" ")
    .map((v) => (v === "-" ? null : Number(v)));

/** How far the phone reaches in a view of a skin of these. */
export function reachOf(skin: string, view: string): Silhouette | null {
  const r = REACHES[`${skin} ${view}`];
  return r === undefined
    ? null
    : { step: r.step, left: listed(r.left), right: listed(r.right), top: listed(r.top), tone: null };
}

const COVER = "1 2 3 4 5 6 7 8 9 * 0 # lsk rsk up down left right select send end power".split(" ");

export interface LargePhone {
  title: string;
  face: Face;
  p: Presenter;
  pose: number;
  cases: (view: string) => Silhouette | null;
}

/** Each pose of them, as its photo and drawn. */
export function largePhones(): LargePhone[] {
  return (
    [
      ["ra-2", communicatorOf(barFace(128, 128, [], COVER))],
      ["rm-12", wideOf(barFace(128, 128, [], COVER))],
    ] as const
  ).flatMap(([id, bare]) => {
    const file = join(SKINS, id, "skin.json");
    const pictures = Object.fromEntries(
      Object.entries(REACHES).map(([, { size }]) => [size.join(), `viewBox="0 0 ${size.join(" ")}"`]),
    );
    const pkg = existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as Skin5Package) : null;
    const sized = Object.fromEntries(
      (pkg?.looks ?? []).flatMap((l) =>
        l.kind === "picture"
          ? l.views.map((v) => [
              v.picture.file,
              pictures[
                (REACHES[`${id} ${v.side}${v.pose === undefined ? "" : `@${String(v.pose)}`}`]?.size ?? []).join()
              ] ?? "",
            ])
          : [],
      ),
    );
    const face: Face = { ...bare, skins: pkg === null ? [] : faceSkinOf(pkg, bare, sized) };
    const photos = face.skins.flatMap((s) => photoPresenter(face, s) ?? []);
    return [...photos, genericPresenter(face, null)].flatMap((p) =>
      face.poses.map((o, pose) => ({
        title: `${id} ${o.id} ${p.kind}`,
        face,
        p,
        pose,
        cases: (view: string) => (p.kind === "picture" ? reachOf(id, view) : null),
      })),
    );
  });
}
