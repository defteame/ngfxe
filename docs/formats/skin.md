<!-- SPDX-License-Identifier: MPL-2.0 -->

# Skin packages: `ngfxe.skin/5`

A skin package says how the apps show a phone:

- as pictures of it, with its screens, keys, lights and moves placed on them;
- as the generic phone drawn in a set of colours;
- or as a 3D model.

This page is the format of a skin package, for whoever makes one or reads one. How the apps use skins is in
[phone skins](../architecture/apps.md#phone-skins), and how to make one in [adding a skin](../guide/adding-a-skin.md).

`ngfxe-skin` reads, writes and checks the format, and is its definition. The JSON Schema
`schemas/ngfxe.skin-5.schema.json` ([2020-12](https://json-schema.org/draft/2020-12)) describes the manifest's form
for any validator or editor. Its `$id` is `https://ngfxe.com/schemas/ngfxe.skin-5.schema.json`. The reader and
[the check](#the-check) hold rules it cannot state.

Each table of fields below is one of the schema's objects, and `cargo xtask skins schema` holds the tables' fields
to it. `cargo xtask gen ts` writes the TypeScript types from the schema into
`src/emulator/libs/app/ngfxe-core/src/generated/skin-5.ts`, each type named `Skin5` and its object's name.

On this page:

- [The package](#the-package): the folder or zip, and its limits
- [The manifest](#the-manifest), [looks](#looks) and [views](#views): their fields
- [Layers](#layers): what a view paints
- [Outlines](#outlines): their points, [drawing](#drawing), [numbers](#numbers) and [validity](#valid)
- [An example](#an-example): a clamshell of two poses
- [Reading and writing](#reading-and-writing): names, order and the canonical text
- [The check](#the-check), and [the built-in packages](#the-built-in-packages)' own rules
- [Versions](#versions)
- [Outlines from SVG](#outlines-from-svg): import and export
- [Commands](#commands)

## The package

A package is a folder holding the manifest `skin.json` and the files it names, or the same zipped as
`<id>.ngfxe-skin`.

A file the manifest does not name is left out with a note. These are left out without one:

- `README.md`, a repository's note;
- `__MACOSX/`, `._*`, `.DS_Store`, `Thumbs.db` and `desktop.ini`.

The zip ([PKWARE's APPNOTE](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT)) holds its members stored or
deflated, each CRC-32 checked, with no encryption and no ZIP64. A `\` in a name is read as `/`. The manifest may stand
at the root or in one top-level folder.

ngfxe writes the zip deterministically, with UTF-8 names and every date 1980-01-01 00:00. `ngfxe skin pack` deflates
a member when that is smaller, and the app's export stores every member.

Limits:

- the manifest at most 1 MiB;
- a package at most 256 MiB with its originals;
- the files a page loads (pictures and models, never an original) at most 32 MiB in all, each picture at most 8 MiB, an
  SVG picture at most 4 MiB, a model at most 16 MiB;
- a raster picture at most 16,384 pixels a side, and an SVG's `viewBox` likewise;
- any list at most 256 entries, and any outline at most 256 points.

## The manifest

The manifest is JSON in UTF-8. A field not marked optional is required. A field the format does not name is refused
wherever it is, `$schema` included. To have an editor check `skin.json`, map the schema to the file in the editor's
own settings.

<!-- schema: package -->

| Field | Rule |
|---|---|
| `schema` | `ngfxe.skin/5` |
| `id` | the package's id: its folder's name and its zip's stem; lower-case letters and digits in hyphen-separated words, at most 64 characters; not `generic`, the built-in Generic skin's |
| `title` | what the package holds, one line of at most 120 characters (`Nokia 6220`) |
| `version` | its revision, a whole number from 1 |
| `author` | who made it |
| `description` | free text about the package and its pictures; optional |
| `fits` | the phones it fits: 1 to 16 type designators (`["RH-20"]`; two where one body is sold under two codes), all of one face; or `["*"]`, every phone, when every look is generic |
| `looks` | 1 to 16 [looks](#looks), in the order a chooser lists them |

## Looks

A look is one way to show the phone. Its kind is one of these:

- `picture`: a picture of each side;
- `generic`: the phone drawn from its face in a set of colours;
- `model`: a 3D model.

<!-- schema: pictureLook genericLook modelLook -->

| Field | Rule |
|---|---|
| `kind` | `picture`, `generic` or `model` |
| `id` | unique in the package; the package id's form, at most 32 characters; not `generic` |
| `title` | its name in a chooser, at most 40 characters (`Dark grey`) |
| `swatch` | the chooser's dot, `#rrggbb`; optional |
| `wears` | the face's parts it shows worn; optional (a picture or a model look) |
| `views` | a picture look's: 1 to 32 [views](#views), at most one per side and pose, a `front` among them |
| `colours` | a generic look's [colours](#colours) |
| `model` | a model look's model, a GLB file with its rights ([below](#models)) |

### Colours

A generic look's colours, each `#rrggbb` and each optional. One left out is the app's own.

<!-- schema: colours -->

| Field | Rule |
|---|---|
| `body_top` | the body, its top |
| `body_edge` | the body's edge |
| `bezel` | around the screen |
| `key` | a key |
| `key_down` | a key held |
| `key_edge` | a key's edge |
| `label` | a key's label |
| `label_lit` | a label under the keypad's light |
| `sub` | a digit key's letters |
| `send` | the call key |
| `send_down` | the call key held |
| `end` | the end key |
| `end_down` | the end key held |

### Models

A model look's `model` is a GLB file of at most 16 MiB with its rights, as a [picture](#pictures) has them (`file`,
`credit`, `terms` or `licence`, `sources`). The GLB's nodes carry the face's names.

An app skips a model look and names it, and the check reads nothing inside the GLB but its header's magic, `glTF`.

## Views

A view is one picture of one side of the phone, in the poses it names, and what it places of the phone's face.

<!-- schema: view -->

| Field | Rule |
|---|---|
| `side` | `front`, `back`, `left`, `right`, `top`, `bottom`, `angle` (an oblique picture, with no screen) or `keyboard` (the [keyboard](#a-keyboard-by-itself) alone, with no screen); with `pose`, it names the view |
| `pose` | the pose it shows the phone in, by the face's pose name, or a list of them (a back that looks the same open and closed); on a phone of several poses every view gives it, on a phone of one none does; optional |
| `picture` | the [picture](#pictures) it draws: its pixels are the view's coordinates |
| `frame` | the part of the picture a window shows, `[x, y, width, height]` in whole pixels |
| `scale` | picture pixels per millimetre of the phone (`8.73`), read in hundredths; optional on a phone of one pose, required on every view of a phone of several, so its poses line up |
| `screens` | where it draws the face's [displays](#screens); optional |
| `keys` | where its [keys](#keys) are tapped, lit and shaded; optional |
| `caps` | the [caps](#caps) that carry two or more keys; optional |
| `lights` | where it shows the face's [lights](#lights); optional |
| `moves` | the places that, grabbed, change the phone's [pose](#poses-and-moves); optional |

### A keyboard by itself

A `keyboard` view is the phone's keyboard alone, laid flat, with a place for each of its keys. It is no part of the
whole phone: the stage never shows it beside the other views, and a key placed on it alone still counts as one the look
has no place for. An app that shows a wide phone's display close up lays it under the display. A photo of a phone seen
from the front shows the keyboard at an angle, so its picture is usually straightened; its `credit` says so.

### Pictures

A view's picture is a raster picture (WebP, PNG or JPEG) or an SVG drawing. It carries its own rights, and a model has
the same rights. A file in the package has its hash and pixel size computed from it, never written.

<!-- schema: picture credited -->

| Field | Rule |
|---|---|
| `file` | its file in the package: ASCII letters, digits, `.`, `_` and `-`, no leading dot, at most 64 characters; a picture `.webp`, `.png`, `.jpg` or `.svg`, a model `.glb` |
| `credit` | whose it is, as a credit line names it, with its year where known (`Nokia press image, 2003`); the apps write "Photo:" or "Drawing:" before it, so its maker comes first |
| `terms` | the publisher's terms, word for word; optional |
| `licence` | an [SPDX](https://spdx.org/licenses/) identifier (`CC-BY-4.0`); optional |
| `sources` | where it was published, best first; optional |
| `original` | a raster picture's alone: the picture as published or taken; optional |
| `cutout` | a raster picture's alone: how `ngfxe skin cutout` makes the picture from `original`; optional |

A source:

<!-- schema: source -->

| Field | Rule |
|---|---|
| `url` | where it was published, `http://` or `https://` |
| `archive` | a saved copy of that `url`; optional |

An original not in the package gives its `sha256` and `size`. The built-in packages keep theirs in the repository of
originals. An original in the package has them computed, and any it gives must match. An original may also be a TIFF.

<!-- schema: original -->

| Field | Rule |
|---|---|
| `file` | its file: in the package, or its name where it is kept |
| `sha256` | its SHA-256, 64 lower-case hex digits; optional (required when the file is not in the package) |
| `size` | its pixel size, `[width, height]`; optional (required when the file is not in the package) |

The licence rule, the same for raster and SVG pictures and for models:

- Every picture gives `credit`.
- A picture with `terms` and no `licence` is a press picture. It ships only in a built-in package, and leaves the app
  only as a built-in picture's bytes, compared by their computed SHA-256.
- Any other picture ships or exports only under `CC-BY-4.0`, `CC-BY-SA-4.0`, `CC0-1.0`, `CC-BY-3.0` or `CC-BY-SA-3.0`,
  with at least one source.
- A picture with an `original` is credited as changed (cut out, reduced, or changed by hand), as CC BY asks.

### Cutout

A picture's cutout says how the picture was made from its original:

- reduced first where it is larger;
- its plain ground found and made transparent;
- its edge given its opacity;
- the view's screens and the holes cut through;
- the frame's shade laid on the screens' glass, where the recipe gives one.

The picture is then a WebP or a PNG, of the original's size or `reduce`'s. `"cutout": {}` takes every default. A
picture changed by hand after its cutout drops `cutout` and keeps `original`.

<!-- schema: cutout -->

| Field | Rule |
|---|---|
| `reduce` | the original reduced to this size, `[width, height]`, first: smaller either way and in its proportions within a pixel; optional |
| `ground` | the ground's colour, `#rrggbb`; optional (`#ffffff`) |
| `tolerance` | how far a pixel of the ground may be from it, its largest channel's difference, 0 to 255; optional (8) |
| `band` | the edge's width in pixels, 1 to 16; optional (3) |
| `holes` | [outlines](#outlines) cut through besides the screens; optional |
| `shade` | the frame's [shade](#shade) on the screens' glass; optional |

#### Shade

On most phones the display's glass lies a little below the frame, and the frame throws a shade on it. The cutout takes
that shade away with the photo's own screen, and `shade` gives it back. It is black, laid over each screen's window (the
screen's box and the hole round it), and the live display beneath it is darker along the frame.

Each side is a list of `[distance, cover]`: whole pixels from that edge of the window, and percent.

<!-- schema: shade -->

| Field | Rule |
|---|---|
| `top` | from the window's top edge down: 2 to 16 pairs; optional |
| `right` | from its right edge in: the same; optional |
| `bottom` | from its bottom edge up: the same; optional |
| `left` | from its left edge in: the same; optional |

- The distances rise from 0, and the last cover is 0. Between two pairs the cover is even.
- A distance is measured straight down, up or across from the window's own edge, so the shade follows a curved one. An
  edge is followed from the screen's middle to both sides, as long as it is flatter than 45°. Past that, round a corner
  or along a side that bulges, it goes on level.
- Where two sides' shades meet, each takes its share of the light the other leaves.
- It shows over a monochrome display, whose glass goes on past its cells, and over the glass beside a colour one. A
  colour display's own pixels the apps keep clear of the picture. Over a monochrome display it goes with *Realistic
  LCD*: with the option off the apps leave it out.

### SVG pictures

An SVG picture is a drawing under a static profile. Its size is its root's `viewBox`, and one user unit is one picture
pixel. So the view's boxes and outlines are in user units, and `scale` is user units per millimetre.

It takes no `original` or `cutout`, and the fit does not run on it. Its outlines are drawn or
[imported](#outlines-from-svg).

The page draws every picture as an image from the file's bytes, never into the page's document, so a drawing stays
sharp at every scale. That image is an `<img>`, or an `<image>` in the editor's canvas.

The check refuses an SVG picture unless all of these hold:

- The file:
  - UTF-8 XML, not compressed (`.svg`, never `.svgz`), at most 4 MiB with its embedded images;
  - no document type declaration, no entity declaration, and no processing instruction but the XML declaration;
  - at most 50,000 elements, nested at most 64 deep;
  - elements and attributes of the SVG namespace, with `xlink:href`, `xml:space` and the namespace declarations
    themselves the only others. An editor's own namespaces, Inkscape's and Sodipodi's, are refused. Save as plain
    SVG.
- The root: `<svg>` with `viewBox="0 0 W H"`, W and H whole numbers from 1 to 16,384, and `width` and `height` equal
  to W and H (bare numbers or `px`).
- Elements:
  - `svg` (the root only), `g`, `defs`, `symbol`, `use`, `title`, `desc`;
  - `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`;
  - `linearGradient`, `radialGradient`, `stop`, `pattern`, `clipPath`, `mask`, `marker`;
  - `image`, holding an embedded PNG, JPEG or WebP only;
  - `style`.

  Any other is refused, among them `script`, `foreignObject`, `a`, every animation element, `text` and its kin,
  `filter` and every `fe*` element, `switch`, `view`, `iframe`, `video`, `audio`, `canvas`, `font` and `font-face`.
  A drawing's lettering is saved as paths, since fonts differ by machine.
- Attributes:
  - the core: `id`, `class`, `style`, `xml:space`, `version`;
  - the root's: `viewBox`, `width`, `height`, `preserveAspectRatio`;
  - geometry: `x`, `y`, `width`, `height`, `rx`, `ry`, `cx`, `cy`, `r`, `x1`, `y1`, `x2`, `y2`, `points`, `d`,
    `pathLength`, `transform`;
  - paint and look: `fill`, `fill-opacity`, `fill-rule`, `stroke`, `stroke-width`, `stroke-opacity`,
    `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, `stroke-dasharray`, `stroke-dashoffset`, `opacity`,
    `color`, `display`, `visibility`, `clip-path`, `clip-rule`, `mask`, `paint-order`, `vector-effect`,
    `shape-rendering`, `image-rendering`, `stop-color`, `stop-opacity`, `offset`, `marker-start`, `marker-mid`,
    `marker-end`;
  - gradients' and patterns': `gradientUnits`, `gradientTransform`, `spreadMethod`, `fx`, `fy`, `fr`, `patternUnits`,
    `patternContentUnits`, `patternTransform`;
  - clips', masks' and markers': `clipPathUnits`, `maskUnits`, `maskContentUnits`, `markerWidth`, `markerHeight`,
    `markerUnits`, `refX`, `refY`, `orient`;
  - `href` and `xlink:href`, on `use`, gradients, patterns and `image` only.

  Any other is refused, every `on…` event attribute among them.
- References:
  - `href` names `#id`, an element of the same file, but on `image`. There it is a base64 `data:` URL of type
    `image/png`, `image/jpeg` or `image/webp`, of a picture at most 16,384 px a side. Its base64 is read as a browser
    reads it: WHATWG's forgiving-base64, white space anywhere, padding optional, a stray `=` refused.
  - `url(…)`, in an attribute or in CSS, names `#id` of the same file and nothing else.
  - Every `#id` named exists.
  - `use` references form no cycle and nest at most 8 deep.
- CSS (the `style` element and attribute):
  - declarations of the paint and look properties above only;
  - no at-rule (`@import`, `@font-face`, `@namespace` and the rest);
  - `url(…)` as above.

How the drawing looks is not checked. The profile makes it safe and static.

### Screens

Where a view draws a display of the face.

<!-- schema: screen -->

| Field | Rule |
|---|---|
| `display` | the display's name in the face (`main`, `sub`) |
| `rect` | where it is drawn, `[x, y, width, height]` in whole pixels, in the display's proportions within 2 %. A monochrome display's dots may be taller than wide: the 8310's 84 × 48 fill 4:3 |
| `rotate` | how far the display's picture is turned clockwise in this view: 0, 90, 180 or 270; at 90 and 270 the box's width and height answer the display's height and width; optional (0) |

### Keys

Where a key is tapped, lit and shaded.

<!-- schema: key -->

| Field | Rule |
|---|---|
| `key` | the face's name of the key (`5`, `lsk`) |
| `pinned` | `true`: set by hand ([below](#caps)); optional (false) |
| `outline` | its [outline](#outlines) |

### Caps

A cap is one piece carrying two or more keys (a rocker, a navigation key's directions). A held key of it is shaded
along the cap's outline, never as a line across the cap.

<!-- schema: cap -->

| Field | Rule |
|---|---|
| `keys` | its keys, by the face's names, in order; each also has its own entry in `keys` |
| `pinned` | `true`: set by hand (below); optional (false) |
| `outline` | its [outline](#outlines) |
| `hole` | where another key sits inside it, an outline; optional |

The [skin editor](../guide/skin-editor.md) sets `pinned` on a key or cap a person draws, reshapes or moves. Its
*Set by hand* box turns it on or off.

The fit (`cargo xtask skins fit`) never moves a pinned outline and does not tie its mirror partner to it. It cuts a
pinned cap's keys from the cap as it is. `cargo xtask skins check` does not hold a pinned outline to the fit threshold
([the built-in packages](#the-built-in-packages)).

The mirror frame finder leaves pinned keys out but counts pinned caps, since a cap set by hand is still one symmetric
shape.

### Lights

Where a view shows a light of the face. A light may be placed more than once.

<!-- schema: light -->

| Field | Rule |
|---|---|
| `light` | the face's id of the light or of its group (`keypad`) |
| `glow` | how far it spreads, 0 to 64 picture pixels; optional (8) |
| `lit` | a picture of the phone with this light on, of the view's picture's size, credited as a [picture](#pictures) is (`file`, `credit`, `terms`, `licence`, `sources`); optional |
| `outline` | its [outline](#outlines) |

A light may bring a picture of its own, the phone with that light on. The view's picture then shows the light off, and
the app fades the light's picture in over it by the light's level. That picture is transparent wherever the light
changes nothing. A light with one draws no glow.

### Moves

A place on the picture that, grabbed, changes the phone's pose.

<!-- schema: move -->

| Field | Rule |
|---|---|
| `to` | the pose it leads to, one the view does not show |
| `outline` | its [outline](#outlines) |

### Poses and moves

A phone of several poses (a clamshell's closed and open, a swivel, a communicator's folded and opened) is drawn by
views of each pose. The face lists its poses: its id, whether the phone itself senses it, how a person holds the phone in
it, the displays seen in it, the keys reached in it, and the poses one switch away.

- On a phone of several poses, every view names its pose, or the poses it shows, and gives `scale`. On a phone of one
  pose, no view names a pose. A look has at most one view per side and pose.
- Each view's `screens`, `keys`, `caps` and `lights` are that pose's. A closed clamshell's front holds its sub display
  and side keys, and its open front the main display and keypad.
- A view's `moves` change the pose when grabbed. Each leads to a pose the view does not show, and lies inside the
  frame and off the screens. No key and move share a pixel.
- The page shows the views of the phone's current pose. A grabbed move asks the phone for its pose. A sensed pose is
  the phone's own switch, and an unsensed one is the look's alone.
- A screen's `rotate` serves a swivel display, or a phone photographed on its side.

## Layers

A view's `picture` is its painted layer, raster or SVG. A light's `lit` picture, where it has one, is painted over it by
the light's level. The view's `screens`, `keys`, `caps`, `lights` and `moves` are tap areas, highlight clips, glow
sources and pose handles, not paint. A drawn phone is one SVG picture, not a second drawing language inside the
manifest.

## Outlines

An outline is one closed shape in a view's picture pixels, x to the right and y down. Keys, caps, lights, moves and
the cutout's holes each have one, and a cap may also have a `hole`. Screens and the frame are boxes,
`[x, y, width, height]`.

An outline is a list of 3 to 256 points, in order round the shape, either way round, from any point. The last point
joins the first.

| Written | The point is |
|---|---|
| `[x, y]` | a corner |
| `[x, y, r]` | a corner rounded to radius `r` (more than 0); both of its sides are straight |
| `{"at": [x, y], "in": [dx, dy], "out": [dx, dy], "smooth": true}` | a curve point |

<!-- schema: curvePoint -->

| Field | Rule |
|---|---|
| `at` | its position, `[x, y]` |
| `in` | the handle of the side that arrives at it, `[dx, dy]` an offset from `at`; optional |
| `out` | the handle of the side that leaves it, an offset from `at`; optional |
| `smooth` | `true` asks an editor to keep the point's two handles in line; it never changes the drawing; optional (false) |

- `in` and `out` are handles, offsets from `at`: `"out": [5, -2]` is a handle 5 px right of the point and 2 px up.
- A side is a curve when the point it leaves has `out` or the point it reaches has `in`. Otherwise it is
  straight.
- `r` rounds a corner whose two sides are both straight. The roundings at the two ends of a side must fit on it.
- The outline must not cross or touch itself, and must enclose at least 1 px². Two points in a row must differ.
- Numbers are pixels in hundredths: `436`, `436.5`, `-2.25`.

Mirroring is not stored. An editor finds a shape's partner by its name and shape.

Some outlines, written out:

A power key: five corners, a polygon.

```json
[[376, 32], [446, 40], [452, 54], [444, 65], [372, 54]]
```

A round 20 px LED: a square whose `r` is half its side.

```json
[[421, 552, 10], [441, 552, 10], [441, 572, 10], [421, 572, 10]]
```

A rounded rectangle is 4 corners with `r`, and a stadium a rectangle with `r` at half its height.

A key with an arched top and two rounded bottom corners.

```json
[{"at": [100, 40], "out": [26.67, -8]}, {"at": [180, 40], "in": [-26.67, -8]}, [180, 80, 6], [100, 80, 6]]
```

The top's handles sit at the chord's thirds, raised by 4/3 of the 6 px rise, which draws within 0.033 px of the true
circular arc.

### Drawing

A point has a position P, which is `at` or the first two numbers. It has an in-handle H⁻ and an out-handle H⁺, each a
vector, [0, 0] where absent. A corner and a rounded corner have no handles.

1. A side from point A to the next point B, the last point's side going to the first:
   - when A has `out` or B has `in`, it is the cubic Bézier with control points A, A + H⁺(A), B + H⁻(B), B;
   - otherwise it is the straight line from A to B, shortened at a rounded end as rule 2 says. A straight piece
     shorter than 10⁻⁶ px is left out.
2. A rounded corner P with radius r. Let u be the unit direction from the point before P to P, and v the unit
   direction from P to the point after it. Then:
   - t = r·|u × v| / (1 + u·v), how far the rounding reaches along each side;
   - h = (4/3)·r·√((1 − u·v)/2) / (1 + √((1 + u·v)/2)), the handle length;
   - the corner is one cubic Bézier from P − t·u, with control points P − (t − h)·u and P + (t − h)·v, to P + t·v.

   The side arriving at P ends at P − t·u, and the side leaving it starts at P + t·v.

These are the only constructions. A reader draws lines and cubics, with +, −, ×, ÷ and √ only.

### Numbers

- Every number (`at`, handles, `r`) is held as whole hundredths of a pixel, under 65,536 px in size. Handles and the
  position of a rounded corner may lie off the picture. A reader rounds each number to hundredths as it reads it:
  n = sign(x)·⌊|x|·100 + 0.5⌋.
- A writer prints each number in its shortest form: `436`, not `436.0`; `0`, not `-0`.
- A writer leaves out a handle that is [0, 0], and writes a curve point with no handle as `[x, y]`, without `smooth`.
  A reader takes either spelling the same way. A radius that rounds to 0 is no rounding.
- A writer rounds a radius that was reduced to fit toward zero, and checks the ring again after rounding.

### Valid

An outline is valid when all of these hold:

1. It has 3 to 256 points.
2. Two consecutive points differ, in hundredths.
3. A rounded corner has both of its sides straight. The point before it has no `out`, and the point after it has no
   `in`.
4. A rounded corner turns. Its two sides are not parallel. This is tested in whole hundredths, so it is exact.
5. On each straight side, the two ends' t (rule 2 of [drawing](#drawing)) add up to no more than the side's length
   plus 10⁻⁶ px.
6. The outline's chord ring is simple and encloses at least 1 px². Simple means no two chords cross or touch, other
   than neighbours at their shared end. In the chord ring:
   - each cubic is cut into n chords of equal parameter steps, with
     n = ⌈√(6·max(|P₀ − 2P₁ + P₂|, |P₁ − 2P₂ + P₃|) / (8 · 1/16))⌉, from 1 to 256;
   - a straight side is one chord;
   - chords shorter than 10⁻⁶ px are dropped.

Only `ngfxe-skin`'s ring module decides validity. Native and WASM builds run the same code, written with + − × ÷ and
√(x·x + y·y) only, so they decide alike.

The face carries each outline's SVG path data (`M L C Z`) and its chord ring, so the page parses no outline. While a
person drags, the skin editor draws with a port of the drawing rules that never decides validity.

## An example

This example is a clamshell of two poses, `closed` and `open`. `XY-1` stands for a phone with those two poses, and
the outlines are short for the example.

```json
{
  "schema": "ngfxe.skin/5", "id": "xy-1-silver", "title": "XY-1 in silver", "version": 1, "author": "A. Person",
  "fits": ["XY-1"],
  "looks": [ {
    "kind": "picture", "id": "silver", "title": "Silver",
    "views": [
      { "side": "front", "pose": "closed",
        "picture": { "file": "closed-front.webp", "credit": "A. Person, 2026", "licence": "CC-BY-4.0",
                     "sources": [ { "url": "https://example.org/xy-1/closed-front.jpg" } ] },
        "frame": [0, 0, 640, 1040], "scale": 9.5,
        "screens": [ { "display": "sub", "rect": [250, 300, 140, 120] } ],
        "keys": [ { "key": "volup",   "outline": [[38, 380], [52, 380], [52, 450, 6], [38, 450, 6]] },
                  { "key": "voldown", "outline": [[38, 470, 6], [52, 470, 6], [52, 540], [38, 540]] } ],
        "moves": [ { "to": "open", "outline": [[120, 40, 20], [520, 40, 20], [520, 90], [120, 90]] } ] },
      { "side": "front", "pose": "open",
        "picture": { "file": "open-front.webp", "credit": "A. Person, 2026", "licence": "CC-BY-4.0",
                     "sources": [ { "url": "https://example.org/xy-1/open-front.jpg" } ] },
        "frame": [0, 0, 640, 1900], "scale": 9.5,
        "screens": [ { "display": "main", "rect": [130, 210, 380, 500] } ],
        "keys": [ { "key": "1", "outline": [[150, 1300, 8], [270, 1300, 8], [270, 1370, 8], [150, 1370, 8]] } ],
        "moves": [ { "to": "closed", "outline": [[120, 900], [520, 900], [520, 960], [120, 960]] } ] },
      { "side": "back", "pose": ["closed", "open"],
        "picture": { "file": "back.webp", "credit": "A. Person, 2026", "licence": "CC-BY-4.0",
                     "sources": [ { "url": "https://example.org/xy-1/back.jpg" } ] },
        "frame": [0, 0, 640, 1040], "scale": 9.5 }
    ] } ]
}
```

- Closed, the front shows the sub display and the side keys, and grabbing the top edge (the move) opens the phone.
- Open, the front shows the main display and the keypad, and grabbing the hinge closes it.
- The back looks the same in both poses, so one view names both.

A communicator has the same shape, with its folded and opened poses, each with its own displays, keys and moves.

## Reading and writing

- Names. `key`, `keys`, `light`, `display`, `pose`, `to` and `wears` use the face's names.
- Order. Every list keeps the author's order.

The canonical text is the manifest as `ngfxe-skin` writes it:

- two spaces an indent;
- each object's fields a line each, in the order of the tables above (an item's name, then its short fields, then its
  outline and hole);
- an outline's points and a shade's pairs one a line;
- every other list of numbers or words on its field's line;
- defaults left out: `rotate` 0, `glow` 8, `pinned` false, `smooth` false, a cutout's `#ffffff` ground, tolerance 8 and
  band 3, an empty list;
- one pose written as a string;
- colours in lower case;
- a newline at the end.

A built-in package's manifest is its canonical text.

## The check

A package is refused unless all of these hold. Not every program holds every rule. The lists after them say which
holds what.

1. Ids have the form of [the manifest](#the-manifest) and [looks](#looks). Look ids are unique in the package.
2. `fits` holds 1 to 16 type designators of phones the build knows, all of one face (the same displays, keys,
   lights, poses and parts it can wear). Or it is `["*"]`, and then every look is generic.
3. A picture look has a `front` view, and at most one view per side and pose. On a phone of several poses every view
   names its pose and gives `scale`. On a phone of one pose no view names one.
4. A file is listed once. An original not in the package gives its `sha256` and `size`. A raster picture is at most
   16,384 px a side. An SVG picture passes [the profile](#svg-pictures) and has no `original` or `cutout`.
5. Each display is placed at most once per view, in its proportions within 2 % (turned by `rotate`), never on an
   `angle` or a `keyboard` view.
6. Keys, caps and moves lie inside the frame, and keys and moves off the screens. Lights and cutout holes lie inside
   the picture. This is measured on each drawn outline's whole-pixel bounds. A light's `lit` picture has the size of
   the view's picture.
7. No two keys, nor a key and a move, share a pixel. This is measured on the chord rings of [valid](#valid).
8. A key's name appears once per view. A key is at least 4 × 4 px.
9. A cap has 2 or more keys. Each of them also has its own entry in `keys`, lies inside the cap within 2 px, and
   belongs to no other cap. A `hole` lies inside its cap.
10. A move's `to` is one of the phone's poses that its view does not show.
11. Every name is the face's: keys, lights, displays, poses and worn parts.
12. Every picture is credited and meets [the licence rule](#pictures). A cutout has its original, of the picture's size
    or `reduce`'s. Its [shade](#shade) needs a screen in the view.
13. Every outline is [valid](#valid).
14. No field the format does not name.

The package's id is its folder's name. `cargo xtask skins check`, the app's list and the web app's import of a folder
hold this, as does any check of a zip whose manifest is in a folder.

Some rules need more than the manifest:

- the files: in rule 4, an original's `sha256` and `size` when it is not in the package, a raster picture's size and
  the SVG profile; in rule 6, lights and cutout holes inside the picture and a `lit` picture's size; in rule 12, a
  cutout's size;
- the phones' faces in the build: in rule 2, the phones known and of one face; in rules 3, 5, 10 and 11, a phone's
  poses, its displays' proportions and the names of its face, which a look must meet to fit that phone.

Which program holds what:

- `ngfxe skin check` holds every rule but the licence rule, each look fitted to each phone the package names. It
  reports a look that does not fit, and refuses the package for that only when no look fits any phone it names.
- The skin editor's findings hold every rule but the licence rule and the rules on the files, each look fitted to
  each phone the package names. Saving the skin holds the rules on its files.
- `cargo xtask skins check` holds every rule for the built-in packages, but does not check that each phone in `fits`
  is known and of one face. Every look must fit each phone its package names that the build knows. A package that
  names no phone the build knows is refused, unless every phone it names is of a family the build leaves out (the
  `tiku` packages, without the feature `tiku`). Such a package is noted, and its looks are not fitted.
- The app holds a package it imports or lists to every rule but the licence rule and the rules on the phones. It
  refuses a failing one and says why: the reader's words ([versions](#versions)), or the errors the check found. The
  Skin editor lists it as unusable, with that reason. A look that does not fit the running phone is not offered.
- The app's export holds every rule but the rules on the phones. Only it and `cargo xtask skins check` (which
  `cargo xtask skins take` runs on what it writes) hold the licence rule.

### The built-in packages

`cargo xtask skins check` holds the built-in packages to rules that are not the format's:

- The manifest is its canonical text, byte for byte, and the folder holds no file the manifest does not name but its
  `README.md`.
- Lights lie on the phone's pixels, and each side key on the side the product catalog's facts give.
- An outline whose fit score is below the threshold is refused, unless it is pinned, a side key, a key of a cap (its
  cap is scored), or listed as `low` in the assets repository's `skins/fit-list.yaml`.
- SVG views are not fitted or scored.

`skins/fit-list.yaml` is a `low:` list of entries `<package>/<look>/<side>/<key>`, each a line `  - "…"`, in
ngfxe's YAML subset ([`ngfxe.skins.fit-list-1.schema.json`](https://ngfxe.com/schemas/ngfxe.skins.fit-list-1.schema.json)).
On a phone of several poses an entry has `@` and the view's poses after the side, joined by `+` (`front@open`,
`back@closed+open`). An entry names a cap by its keys joined by `_`. The check refuses a stale entry and a list not in
its canonical form. The reason for an entry is in the commit that adds it.

The mirror frame (the fit's and the skin editor's) is found, never stored. It is found from the face's named pairs and
middle keys, a part's middle being the area centroid of its chord ring. It has three parts:

- a line, anchored across from the keys' middle;
- the keystone of the keypad's plane across the line;
- a skew, the oblique reflection's lean: how far along the line a point's image moves per pixel across it.

A photo taken almost square on has almost no keystone, and the perspective's centre then lies far off the picture.
Anchored there, the frame would be read through numbers thousands of pixels away. The skew carries that centre's offset
along the line instead, and stays small.

Such a photo also leaves the fit little to tell a small keystone from a far centre. The 3100's blue front's frame is
settled to about 3e-3 px along that trade: anchoring it again moved its mirror images by 3.26e-3 px, and its misfit went
from 9.26e-4 px to 9.12e-4 px. Every other built-in view's frame holds to 1e-6 px.

## Versions

`ngfxe.skin/5`, this page, is the only schema read.

- A manifest of an earlier schema (`ngfxe.skin/4` to `/2`, or `ngfxe.skin/1`'s `skin.toml`) is refused: "made for an
  older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only."
- So is one of a later schema: "made by a newer ngfxe".

A new field or look kind comes with a newer app, and the schema string stays `ngfxe.skin/5`. An older app refuses such
a package ("made by a newer ngfxe: the field `art` is unknown") until it is updated.

A look of a kind the app knows but cannot draw is skipped and named. The package's other looks work.

A breaking change is a new schema, and the previous one is then refused.

## Outlines from SVG

Outlines can be drawn in another editor and imported, with `ngfxe skin import-svg` or the skin editor's
*Import outlines from SVG…*. They are exported the same way (`export-svg`). The import writes ordinary outlines and
keeps no link to the SVG.

A shape's name is its `inkscape:label` if it has one, else its `id`. The name is a kind and the face's name, joined by
`-`:

| Name | Becomes |
|---|---|
| `key-<key>` | that key's outline |
| `cap-<key>_<key>…` | the cap of those keys, in that order |
| `caphole-<key>_<key>…` | that cap's `hole` |
| `screen-<display>` | that screen's `rect`: the shape's bounding box, each edge rounded to the nearest whole pixel; its `rotate` kept, 0 for a new screen |
| `light-<light>` | a placement of that light; several shapes of one light are several placements, in document order |
| `move-<pose>` | the move that leads to that pose |
| `hole-<n>` | the n-th cutout hole (raster pictures only) |

An XML id cannot hold `*` or `#`, so those keys are named `key-star` and `key-hash`.

- A shape whose name starts with none of these kinds is left alone.
- A shape of a known kind whose name is not the face's is refused and named.
- Two shapes of one name (lights apart) are both refused.
- Each imported ring is checked as [valid](#valid), and a failing one is refused with its rule and place.

The SVG's root has `viewBox="0 0 W H"` (or a `width` of W and a `height` of H in px), W × H the view's picture size,
so one user unit is one picture pixel. Every transform is applied.

A curve point is `smooth` where its drawn tangents meet within 3°. A handle shorter than 0.05 px (other editors'
noise) is left out.

So that a view exported and imported again comes back as it was, an export writes what path data cannot say beside
it:

- a rounded corner's tangent points to millionths of a pixel, so its place is found again in hundredths;
- in the format's namespace (`xmlns:ngfxe="https://ngfxe.com/schemas/ngfxe.skin-5.schema.json"`), each point whose
  `smooth` its drawing does not show, by its place on its path:
  - `ngfxe:smooth="x y …"` for a point smooth though its tangents are apart;
  - `ngfxe:not-smooth="x y …"` for one not smooth though they meet.

A point moved in another editor is no longer at its listed place, and its drawing decides.

## Commands

| Command | What |
|---|---|
| `ngfxe skin check <dir or file>` | a package (a folder, its `skin.json` or a `.ngfxe-skin`) checked, and fitted to the phones it names |
| `ngfxe skin pack <dir> [--out FILE] [--no-originals]` | the package zipped (`<id>.ngfxe-skin`), checked first; `--no-originals` leaves the originals out |
| `ngfxe skin unpack <file>` | a zipped package back to a folder, checked first |
| `ngfxe skin cutout <dir>` | each raster view's picture made from its original by its cutout |
| `ngfxe skin import-svg <package> <look>/<side>[@<pose>] <file.svg> [--dry-run]` | outlines read from an SVG by their names, written into the package's `skin.json` in canonical text |
| `ngfxe skin export-svg <package> <look>/<side>[@<pose>] [<out.svg>]` | a view's outlines written as an SVG sized to its picture, each a `<path>` named as above |
| `cargo xtask skins check` | every built-in package checked, fitted to the phones it names that the build knows, and held to [their rules](#the-built-in-packages) |
| `cargo xtask skins fit [--only PKG[/SKIN]] [--keys A,B] [--score] [--write] [--report FILE]` | the built-in packages' key and cap outlines scored against their pictures' edges and fitted onto them ([adding a skin](../guide/adding-a-skin.md)) |
| `cargo xtask skins schema` | the schema's own form, the built-in packages and the reader's fixtures read by the reader, and this page's tables held to the schema's fields |
| `cargo xtask skins take <file or dir>... [--as <id>] [--dry-run]` | an exported copy of a built-in package, corrected in the skin editor, written back over the built-in: its looks and description taken, its pictures held to the built-in's byte for byte ([correcting a built-in skin](../guide/adding-a-skin.md#correcting-a-built-in-skin)) |
| `cargo xtask gen ts` | the format's TypeScript types written from the schema |
