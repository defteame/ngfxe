// SPDX-License-Identifier: MPL-2.0
// The demo core's own skins, each as a skin's folder holds it (`./demos/<id>/`: `skin.json` and SVG drawings): a
// two-pose clamshell (`demo-poses`, `?core=demo&skins=poses`), the Demo Phone as an SVG drawing (`demo-svg`,
// `skins=svg`), the Demo Phone on its side with its screen turned (`demo-turned`, `skins=turned`), and for the Skins
// page (`skins=library`) the Demo Phone in colour (`demo-colours`) and a plain generic phone (`demo-plain`).
// `faceSkinOf` gives a skin's picture looks as the face carries them (a real core's work, here `./mockOutlines.ts`).
// And two phones with no skin, which the page draws: a communicator with a keyboard inside (`skins=communicator`), and
// one whose front is a wide display that takes touch (`skins=wide`).

import { posesOf, viewKey, type FacePose, type Skin5Package, type Skin5View, type SkinPackage } from "@ngfxe/core";

import coloursBlue from "./demos/demo-colours/front-blue.svg?raw";
import coloursRed from "./demos/demo-colours/front-red.svg?raw";
import coloursLooks from "./demos/demo-colours/looks.json?raw";
import plainManifest from "./demos/demo-plain/skin.json?raw";
import posesBack from "./demos/demo-poses/back.svg?raw";
import posesClosed from "./demos/demo-poses/closed-front.svg?raw";
import posesOpen from "./demos/demo-poses/open-front.svg?raw";
import posesManifest from "./demos/demo-poses/skin.json?raw";
import svgFront from "./demos/demo-svg/front.svg?raw";
import svgManifest from "./demos/demo-svg/skin.json?raw";
import turnedFront from "./demos/demo-turned/front-side.svg?raw";
import turnedManifest from "./demos/demo-turned/skin.json?raw";
import { faceOutline } from "./mockOutlines";
import type { Face, KeyKind, KeyMark, KeyPlace, Skin, SkinView } from "./types";

/** The titles of the sides. */
const SIDE_TITLES: Record<Skin5View["side"], string> = {
  front: "Front",
  back: "Back",
  left: "Left",
  right: "Right",
  top: "Top",
  bottom: "Bottom",
  angle: "Angle",
  keyboard: "Keyboard",
};

/** A view's button word, as the shell gives it: its side's, with its poses where it names any (`Front, open`). */
function viewTitle(v: Pick<Skin5View, "side" | "pose">): string {
  const poses = posesOf(v);
  return poses.length === 0 ? SIDE_TITLES[v.side] : `${SIDE_TITLES[v.side]}, ${poses.join(" and ")}`;
}

/** A colour `#rrggbb` as red, green, blue. */
function rgbOf(hex: string | undefined): [number, number, number] | null {
  const m = hex === undefined ? null : /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
  if (m === null) return null;
  return [parseInt(m[1] ?? "0", 16), parseInt(m[2] ?? "0", 16), parseInt(m[3] ?? "0", 16)];
}

/** The pixel size of an SVG drawing: its root's `viewBox`. */
function svgSize(svg: string): [number, number] {
  const m = /viewBox="0 0 (\d+) (\d+)"/.exec(svg);
  return [Number(m?.[1] ?? 1), Number(m?.[2] ?? 1)];
}

/** A skin's picture looks as `face` carries them: places by the face's indices (unknown names dropped), outlines
 *  drawn, pictures sized by their SVGs. */
export function faceSkinOf(
  pkg: Skin5Package,
  face: Pick<Face, "names" | "displays" | "poses" | "lights">,
  pictures: Readonly<Record<string, string>>,
): Skin[] {
  const key = (name: string) => face.names.indexOf(name);
  const pose = (id: string) => face.poses.findIndex((p) => p.id === id);
  const display = (id: string) => face.displays.findIndex((d) => d.id === id);
  const view = (v: Skin5View): SkinView => ({
    id: viewKey(v),
    side: v.side,
    poses: posesOf(v)
      .map(pose)
      .filter((i) => i >= 0),
    title: viewTitle(v),
    credit: v.picture.credit,
    file: v.picture.file,
    sha256: "",
    bytes: (pictures[v.picture.file] ?? "").length,
    format: "svg",
    size: svgSize(pictures[v.picture.file] ?? ""),
    frame: v.frame,
    scale: v.scale ?? null,
    screens: (v.screens ?? [])
      .map((s) => ({ display: display(s.display), rect: s.rect, rotate: s.rotate ?? 0 }))
      .filter((s) => s.display >= 0),
    keys: (v.keys ?? []).map((k) => ({ key: key(k.key), outline: faceOutline(k.outline) })).filter((k) => k.key >= 0),
    moves: (v.moves ?? []).map((m) => ({ to: pose(m.to), outline: faceOutline(m.outline) })).filter((m) => m.to >= 0),
    ...(v.lights === undefined
      ? {}
      : {
          lights: v.lights
            .filter((l) => face.lights.some((x) => x.id === l.light || x.group === l.light))
            .map((l) => ({ light: l.light, outline: faceOutline(l.outline), glow: l.glow ?? 8 })),
        }),
    ...(v.caps === undefined
      ? {}
      : {
          caps: v.caps.map((c) => ({
            keys: c.keys.map(key).filter((i) => i >= 0),
            outline: faceOutline(c.outline),
            ...(c.hole === undefined ? {} : { hole: faceOutline(c.hole) }),
          })),
        }),
  });
  return pkg.looks.flatMap((l): Skin[] =>
    l.kind === "picture"
      ? [
          {
            package: pkg.id,
            id: l.id,
            kind: "picture",
            installed: false,
            title: l.title,
            package_title: pkg.title,
            swatch: rgbOf(l.swatch),
            views: l.views.map(view),
            colours: [],
          },
        ]
      : [],
  );
}

/** A picture look's front view (its first of side front), or none for a look of another kind. */
function frontView(look: Skin5Package["looks"][number] | undefined): Skin5View | undefined {
  return look?.kind === "picture" ? look.views.find((v) => v.side === "front") : undefined;
}

/** A picture look's front picture's file, or null for a look of another kind. */
function frontOf(look: Skin5Package["looks"][number] | undefined): string | null {
  return frontView(look)?.picture.file ?? null;
}

/** A skin as the library lists it (built in, its checks passing): each look with its front picture and where the
 *  phone stands in it; its card's picture is its first picture look's front. */
export function listed(pkg: Skin5Package): SkinPackage {
  const first = pkg.looks.find((l) => l.kind === "picture");
  return {
    id: pkg.id,
    title: pkg.title,
    built_in: true,
    skins: pkg.looks.map((l) => ({
      id: l.id,
      title: l.title,
      kind: l.kind,
      swatch: rgbOf(l.swatch),
      front: frontOf(l),
      frame: frontView(l)?.frame ?? null,
    })),
    fits: [...pkg.fits],
    ...(pkg.description === undefined ? {} : { description: pkg.description }),
    findings: [],
    files: [...new Set(pkg.looks.flatMap((l) => (l.kind === "picture" ? l.views.map((v) => v.picture.file) : [])))],
    front: frontOf(first),
  };
}

/** The Demo Phone in colour (`demo-colours`): the demo's front as three picture looks
 *  (`./demos/demo-colours/looks.json`), built in beside the demo's own. */
export function coloursPackage(
  base: Skin5Package,
  front: string,
): { pkg: Skin5Package; pictures: Record<string, string> } {
  const first = base.looks[0];
  const view = first?.kind === "picture" ? first.views.find((v) => v.side === "front") : undefined;
  if (view === undefined) throw new Error("the demo's package has no front");
  const looks = (JSON.parse(coloursLooks) as { looks: { id: string; title: string; swatch: string; file: string }[] })
    .looks;
  const drawn: Record<string, string> = {
    "front.svg": front,
    "front-blue.svg": coloursBlue,
    "front-red.svg": coloursRed,
  };
  return {
    pkg: {
      ...base,
      id: "demo-colours",
      title: "Demo Phone in colour",
      description: "Graphite, blue and red, each from the front. The demo core's own drawings.",
      looks: looks.map((l) => ({
        kind: "picture" as const,
        id: l.id,
        title: l.title,
        swatch: l.swatch,
        views: [{ ...view, picture: { ...view.picture, file: l.file } }],
      })),
    },
    pictures: Object.fromEntries(looks.map((l) => [l.file, drawn[l.file] ?? front])),
  };
}

/** A plain phone of every model (`demo-plain`): generic looks in silver and black, no picture. Built in. */
export function plainPackage(): Skin5Package {
  return manifest(plainManifest);
}

// ---------------------------------------------------------------------------------------------------------------------
// The demo's packages, as their folders hold them.

/** A package's manifest, as its folder's `skin.json` spells it. */
function manifest(text: string): Skin5Package {
  return JSON.parse(text) as Skin5Package;
}

/** The two-pose phone's type designator. */
export const POSES_PRODUCT = "EF-56";

/** The two-pose phone's poses, its default first; neither is sensed (the person chooses the pose). */
export function posesOfFace(names: readonly string[]): FacePose[] {
  const all = names.map((_, i) => i);
  const outside = ["volup", "voldown", "charger", "headset", "simout"]
    .map((n) => names.indexOf(n))
    .filter((i) => i >= 0);
  return [
    { id: "closed", title: "Closed", sensed: false, hold: "upright", displays: [1], keys: outside, next: [1] },
    { id: "open", title: "Open", sensed: false, hold: "upright", displays: [0], keys: all, next: [0] },
  ];
}

/** The two-pose phone's displays: its main display in the lid, its sub display on the lid's outside. */
export const POSES_DISPLAYS = [
  { id: "main", w: 128, h: 128 },
  { id: "sub", w: 96, h: 64 },
];

/** The communicator's type designator. */
export const COMMUNICATOR_PRODUCT = "GH-78";

/** The communicator's displays: the wide one inside, and its cover's. */
export const COMMUNICATOR_DISPLAYS = [
  { id: "main", w: 640, h: 200, commands: 85 },
  { id: "cover", w: 130, h: 130 },
];

/** Its keyboard's rows from the top, as the Nokia 9500's: a key's name, its width in eighths of a letter's key and its
 *  height in rows where it is not a letter's size; `_` is a gap a key of the row above or beside it fills. */
const KEYBOARD_ROWS = [
  "desk:13 telephone:13 messaging:13 web:13 contacts:13 documents:13 calendar:13 myown:13",
  "esc 1 2 3 4 5 6 7 8 9 0 equals backspace",
  "tab q w e r t y u i o p hash enter:8:2",
  "caps a s d f g h j k l semicolon quote",
  "lshift z x c v b n m up slash stick:16:2 rshift",
  "ctrl func comma fullstop space:24 left down right _:16 menu",
];

/** The keys of its keyboard and beside its inner display, each with its place. */
function insideKeys(): [string, KeyPlace][] {
  const keys: [string, KeyPlace][] = [1, 2, 3, 4].map((n) => [
    `cba${n}`,
    { on: "display", side: "right", slot: n - 1 },
  ]);
  KEYBOARD_ROWS.forEach((line, row) => {
    let start = 0;
    for (const cell of line.split(" ")) {
      const [name = "", w = "8", h = "1"] = cell.split(":");
      const place: KeyPlace = { on: "keyboard", row, start, width: Number(w), rows: Number(h) };
      if (name === "stick") {
        keys.push(["kb-stick", { ...place, part: "centre" }]);
        for (const part of ["up", "right", "down", "left"] as const)
          keys.push([`kb-stick-${part}`, { ...place, part }]);
      } else if (name !== "_") keys.push([`kb-${name}`, place]);
      start += Number(w);
    }
  });
  return keys;
}

/** What its keyboard types: its letters, its digits and its space, with the keys that are held for others and those that
 *  open a program. */
function typingOf(names: readonly string[]): NonNullable<Face["typing"]> {
  const at = (key: string) => names.indexOf(`kb-${key}`);
  const letters = Array.from("qwertyuiopasdfghjklzxcvbnm");
  return {
    shift: [at("lshift"), at("rshift")],
    third: at("func"),
    third_apart_ms: 210,
    ctrl: at("ctrl"),
    programs: (KEYBOARD_ROWS[0] ?? "").split(" ").map((cell) => at(cell.split(":")[0] ?? "")),
    keys: [
      ...letters.map((l) => ({ key: at(l), alone: l, shift: l.toUpperCase() })),
      ...Array.from("1234567890").map((d) => ({ key: at(d), alone: d })),
      { key: at("space"), alone: " " },
    ],
  };
}

/** The communicator's face from the demo board's: closed a phone, held upright; open another machine, held sideways,
 *  its keyboard and the keys beside its wide display. It starts closed, and its lid's switch tells it. Its
 *  power key switches its telephone alone, and does so closed. */
export function communicatorOf(face: Face): Face {
  const inside = insideKeys();
  const cover = face.names.flatMap((name, k) => (face.kinds[k] === "press" && name !== "hook" ? [k] : []));
  const power = face.functions.flatMap((of, k) => (of.includes("power") ? [k] : []));
  const names = [...face.names, ...inside.map(([n]) => n)];
  const typing = typingOf(names);
  return {
    ...face,
    names,
    kinds: [...face.kinds, ...inside.map((): KeyKind => "press")],
    functions: [...face.functions, ...inside.map(() => [])],
    places: [...face.names.map((_, k) => face.places?.[k] ?? null), ...inside.map(([, place]) => place)],
    about: face.about.replace("screen         128 x 128", "screens        640 x 200, 130 x 130"),
    lcd_w: 640,
    lcd_h: 200,
    displays: COMMUNICATOR_DISPLAYS.map((d) => ({ ...d })),
    form: "communicator",
    typing,
    // the key map's lines name the program keys by their order
    strokes: (typing.programs ?? []).map((key, i) => ({ name: `kb-program-${String(i + 1)}`, key })),
    power_key: "telephone",
    poses: [
      { id: "closed", title: "Closed", sensed: true, hold: "upright", displays: [1], keys: cover, next: [1] },
      {
        id: "open",
        title: "Open",
        sensed: true,
        hold: "right",
        displays: [0],
        keys: inside.map((_, i) => face.names.length + i),
        unanswered: power,
        next: [0],
      },
    ],
  };
}

/** The type designator of the phone whose front is one wide display. */
export const WIDE_PRODUCT = "JK-90";

/** Its keys' places, as the Nokia 7710's: the navigation key over two keys left of the display, three right of it, three
 *  on the top edge, one on the right. */
const WIDE_PLACES: Record<string, KeyPlace> = {
  menu: { on: "display", side: "left", slot: 0 },
  home: { on: "display", side: "left", slot: 1 },
  app1: { on: "display", side: "right", slot: 0 },
  app2: { on: "display", side: "right", slot: 1 },
  back: { on: "display", side: "right", slot: 2 },
  send: { on: "edge", side: "top", slot: 0 },
  end: { on: "edge", side: "top", slot: 1 },
  voice: { on: "edge", side: "top", slot: 2 },
  power: { on: "edge", side: "right", slot: 0 },
};

/** The signs on them, as the Nokia 7710's. */
const WIDE_MARKS: Record<string, KeyMark> = {
  up: "dot",
  down: "dot",
  left: "dot",
  right: "dot",
  menu: "bars",
  home: "programs",
  app1: "dot_high",
  app2: "dot_low",
  back: "triangle",
};

/** The face, from the demo board's, of a phone held sideways whose front is one wide display that takes touch, with no
 *  number keys. Its power key opens a list, where OK switches it off, or the key held on. */
export function wideOf(face: Face): Face {
  const more = ["select", ...Object.keys(WIDE_PLACES)].filter((name) => !face.names.includes(name));
  const names = [...face.names, ...more];
  const pad = ["up", "right", "down", "left", "select"];
  return {
    ...face,
    names,
    kinds: [...face.kinds, ...more.map((): KeyKind => "press")],
    functions: [...face.functions, ...more.map(() => [])],
    titles: names.map((name) => (name === "home" ? "Desk key" : null)),
    marks: names.map((name) => WIDE_MARKS[name] ?? null),
    places: names.map((name) => WIDE_PLACES[name] ?? null),
    about: face.about.replace("screen         128 x 128", "screen         640 x 320"),
    lcd_w: 640,
    lcd_h: 320,
    displays: [{ id: "main", w: 640, h: 320, touch: true }],
    power_key: "list",
    poses: [
      {
        id: "front",
        title: "Front",
        sensed: false,
        hold: "right",
        displays: [0],
        keys: [...pad, ...Object.keys(WIDE_PLACES)].map((name) => names.indexOf(name)),
        next: [],
      },
    ],
  };
}

/** The two-pose phone's package (`demo-poses`). */
export function posesPackage(): Skin5Package {
  return manifest(posesManifest);
}

/** The two-pose phone's drawings, by their files. */
export function posesPictures(): Record<string, string> {
  return { "closed-front.svg": posesClosed, "open-front.svg": posesOpen, "back.svg": posesBack };
}

/** The Demo Phone drawn's package (`demo-svg`). */
export function svgPackage(): Skin5Package {
  return manifest(svgManifest);
}

/** The Demo Phone drawn's picture, by its file. */
export function svgPictures(): Record<string, string> {
  return { "front.svg": svgFront };
}

/** The Demo Phone on its side's package (`demo-turned`). */
export function turnedPackage(): Skin5Package {
  return manifest(turnedManifest);
}

/** The Demo Phone on its side's picture, by its file. */
export function turnedPictures(): Record<string, string> {
  return { "front-side.svg": turnedFront };
}
