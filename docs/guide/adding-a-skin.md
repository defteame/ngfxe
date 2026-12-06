<!-- SPDX-License-Identifier: MPL-2.0 -->

# Adding a skin

A skin shows a phone in the app: a picture of it with its screen, keys and lights placed on it
([phone skins](../architecture/apps.md#phone-skins)). A skin is a package: a folder with a manifest, `skin.json`, whose
fields are [the skin format](../formats/skin.md)'s (the JSON Schema `schemas/ngfxe.skin-5.schema.json` is its
authority). This page takes a skin from a photograph or a drawing to a package ngfxe ships: a folder `skins/<package>/`
of the assets repository, mounted at `modules/ngfxe-assets/`, holding `skin.json`, a `README.md` and the pictures the
app draws, nothing else.

## What you need

- A clone with its submodules ([getting the code](running-ngfxe.md#getting-the-code)), Rust, and Node.js to see the
  skin in the web app.
- The command line, `ngfxe`: `cargo build --release -p ngfxe-cli`.
- A phone ngfxe runs. A skin names its product (`RH-20`), and its displays, keys, lights and poses by that phone's
  face: `main`, `lsk`, `5`, `power`, `grip.upper-left`, `open`. The checks refuse a wrong name and list the phone's
  names.

## 1. Choose the picture

A good photograph shows one side of the phone square on and whole, on a plain ground (white is best), evenly lit, the
display and every key's edge sharp. A front view is the minimum; a back or a side is another view of the same look,
and each colour of the phone a look of its own. A phone that opens has views of each pose
([phones that open](#phones-that-open)).

A skin may also be drawn: an SVG picture, saved as plain SVG and sized in the picture pixels its outlines use
([SVG pictures](../formats/skin.md#svg-pictures)). It has no original and no cutout, and the fit does not run on it:
skip step 4 and the fit in step 5.

Each picture records its rights by [the licence rule](../formats/skin.md#pictures):

- A press photograph, as the built-in packages use, ships only in a built-in package, unaltered apart from the cutout
  ([`skin-photographs`](../decisions.md#skin-photographs)). It records its `credit` with its year
  (`Nokia press image, 2003`), its `terms` word for word (or `Not known: …` and why), and its `sources`: where it was
  published (`url`) and an archived copy (`archive`, such as a [Wayback Machine](https://web.archive.org) capture).
  The full-size photograph is never committed: the view's `original` names it with its SHA-256 and pixel size
  ([`skin-cutouts`](../decisions.md#skin-cutouts)).
- Any other picture, your own photograph or drawing among them, needs a licence that allows redistribution
  ([`skin-licensed-pictures`](../decisions.md#skin-licensed-pictures)), named by its
  [SPDX](https://spdx.org/licenses/) identifier (`CC-BY-4.0`), with its `credit` and at least one source.

## 2. Start the package

Make the package outside the repositories, in a folder named by its id: the model's type designator in lower case
(`rh-20`). Keep the original photograph in another folder, which the tools take as `--originals`. Once the picture is
cut and the keys have first outlines ([step 5](#5-the-keys)), move the package into `modules/ngfxe-assets/skins/`:
every build of ngfxe reads the packages there and fails on one that is not right.

A first `skin.json`, for one front view:

```json
{
  "schema": "ngfxe.skin/5",
  "id": "rh-20",
  "title": "Nokia 6220",
  "version": 1,
  "author": "your name",
  "description": "The Nokia 6220 in dark grey, from Nokia's 2003 press photo, cut out of its white ground.",
  "fits": ["RH-20"],
  "looks": [
    {
      "kind": "picture",
      "id": "grey",
      "title": "Dark grey",
      "swatch": "#4a4d52",
      "views": [
        {
          "side": "front",
          "picture": {
            "file": "grey-front.webp",
            "credit": "Nokia press image, 2003",
            "terms": "the terms, word for word",
            "sources": [{ "url": "…", "archive": "…" }],
            "original": { "file": "grey-front-original.jpg", "sha256": "…", "size": [624, 1020] },
            "cutout": {}
          },
          "frame": [83, 22, 437, 966],
          "scale": 8.73,
          "screens": [{ "display": "main", "rect": [183, 216, 245, 247] }],
          "keys": [{ "key": "5", "outline": [[258, 708], [350, 708], [350, 758], [258, 758]] }],
          "caps": [{ "keys": ["up", "right", "down", "left"], "outline": [[242, 498], [367, 498], [367, 629], [242, 629]] }]
        }
      ]
    }
  ]
}
```

- Coordinates are the picture's pixels; a box is `[x, y, width, height]`, and an outline a list of points
  ([outlines](../formats/skin.md#outlines)): `[x, y]` a corner, `[x, y, r]` a rounded corner, or a curve point with
  handles.
- `description` is the package's only free text.
- An original kept outside the package gives its `sha256` and `size`, and the checks hold the file to them when it is
  at hand. A picture's own hash and size are computed, never written.
- `skin.json` takes no `$schema` key. To have your editor check it, map the schema in its settings; in
  [VS Code](https://code.visualstudio.com):
  `"json.schemas": [{ "fileMatch": ["**/skins/*/skin.json"], "url": "./schemas/ngfxe.skin-5.schema.json" }]`.
- The tools write `skin.json` in its [canonical text](../formats/skin.md#reading-and-writing), which a built-in
  package's manifest must be, byte for byte.

## 3. Frame, scale and screen

- `frame`: what a window shows, the phone's outline on the ground and about 16 pixels of ground round it.
- `scale`: picture pixels per millimetre of the phone, its length on the picture over its published length (934 pixels
  for 107 mm is `8.73`). It gives the phone its real size on screen.
- `screens`: where a display of the face is drawn (`main`, or `sub` on a phone with a second), the display's glass
  with its edges rounded outward, in the display's proportions within 2 %. `rotate` (0, 90, 180, 270) turns a display
  shown turned in that view.

## 4. Cut the phone out

From the folder that holds the package's folder:

```sh
ngfxe skin cutout rh-20 --originals <folder of the original>
```

This makes each raster view's transparent picture from its original by the view's
[`cutout` recipe](../formats/skin.md#cutout): the ground's colour, how far a pixel may be from it and still be ground
(`tolerance`), the edge's width (`band`, whose pixels take their opacity from their colour so no halo remains), and
any holes besides the screens, which are always cut through. `"cutout": {}` takes every default.

Look at the result over a dark and a light ground, adjust the recipe and run it again. A built-in picture is a lossless
WebP with an alpha channel, at most 4,096 pixels long (`reduce` shrinks a larger original first). A lossless optimiser,
such as [libwebp](https://developers.google.com/speed/webp)'s `cwebp -lossless -z 9 -exact`, may shrink the file
afterwards: the checks hold its pixels, not its bytes.

## 5. The keys

Each key the picture shows is an entry of the view's `keys`: the face's name of the key and its `outline`, the key
cap's face, which is also where a click or a tap presses it. Keys on one piece, such as a rocker or a navigation key's
directions, are a cap in `caps`: its keys, its outline, and the hole another key sits in
([the fields](../formats/skin.md#keys)). Each key of a cap has its own entry in `keys` too.

First outlines: give each key a rough outline (four corners are enough), keep each inside its cap and clear of the
others (two keys that share a pixel are refused), and give each cap a rough outline too. Then:

```sh
ngfxe skin check rh-20 --originals <folder of the original>
```

It says *valid*, or *NOT valid* with each error, and the phones the skin fits; its notes add the phone's keys the skin
does not place (the charger, the headset: the menu offers those).

Keys traced over the picture in a vector editor are imported by their names
([outlines from SVG](../formats/skin.md#outlines-from-svg)): a shape named `key-5` becomes key 5's outline,
`cap-up_right_down_left` that cap's, `screen-main` the main screen's box.

```sh
ngfxe skin export-svg rh-20 grey/front grey-front.svg   # the view's outlines, to trace and correct over the picture
ngfxe skin import-svg rh-20 grey/front grey-front.svg   # read back by their names into skin.json
```

[The skin editor](skin-editor.md) draws and corrects outlines on the picture itself: the Pen's quick polygons, rounded
corners, bent sides, mirror mode, *Place* from the structure, the check's findings and outlines to and from SVG.

The fit: once the package is valid, move the folder to `modules/ngfxe-assets/skins/rh-20/` and let the fit put each
outline of a photograph on its cap's edge:

```sh
cargo xtask skins fit --only rh-20 --score            # each outline's score against the caps' edges
cargo xtask skins fit --only rh-20 --write            # the fitted outlines written into skin.json
cargo xtask skins fit --only rh-20 --report fit.json  # every score and point, before and after
```

The fit moves each outline onto its cap's edge, finds the keypad's centre line, and fits each pair of keys that mirror
each other as one shape. It prints how much of each outline lies on its edge before and after, and ends
`skins fit: 0 outline(s) below the threshold after the fit`.

- A side key, which a front picture shows only as a rim, is placed by its name, not traced, and the fit leaves it.
- A key the fit cannot place keeps its first outline (*its cap could not be cut: kept*): draw it by hand and mark it
  `"pinned": true`. The fit never moves a pinned outline, and the check does not hold it to the threshold
  ([`pinned`](../formats/skin.md#caps)).
- Any other outline below the threshold is refused by the check unless it is listed as `low` in the assets
  repository's `skins/fit-list.json` ([the built-in packages](../formats/skin.md#the-built-in-packages)); the commit
  that lists it says why.

## 6. Lights

Where the picture shows the phone's lights (the 3220's grips, the 5140's torch), each is an entry of the view's
`lights`: the face's light or group id (`grip.upper-left`), its outline, on the phone and not on the ground beside it,
and how far it glows (`glow`, up to 64 picture pixels). The keypad's light needs no entry: it glows on the outlined
keys ([the fields](../formats/skin.md#lights)).

## Phones that open

A clamshell, a swivel or a communicator has a view of each pose: each view names its `pose` (`closed`, `open`, by the
face's names) or the poses it shows (a back that looks the same open and closed), and gives its `scale`, so the poses
line up. Each view places what that pose shows: a closed clamshell's front its sub display and side keys, its open
front the main display and the keypad. A view's `moves` change the pose when grabbed, each leading to a pose the view
does not show ([poses and moves](../formats/skin.md#poses-and-moves)).

## 7. Check it, and see it

```sh
ngfxe skin check modules/ngfxe-assets/skins/rh-20 --originals <folder of the original>
cargo xtask skins schema
cargo xtask skins check
```

`ngfxe skin check` checks any package, a folder or a `.ngfxe-skin` ([its rules](../formats/skin.md#the-check)), and
fits it to the phones it names. `cargo xtask skins schema` holds the schema to the reader and the format page.
`cargo xtask skins check` adds [the built-in packages' rules](../formats/skin.md#the-built-in-packages) and every
product's default skin; with `--originals <folder>` (the originals under `skins/<package>/` in it) it also makes each
view again from its original.

To see it, pack it, which checks it first:

```sh
ngfxe skin pack modules/ngfxe-assets/skins/rh-20 --no-originals --out rh-20.ngfxe-skin
```

Drop the `.ngfxe-skin` on a running app, or import it with *Skin editor* on Home's bar. Choose it in *View › Look*,
then hover and press every key, in light and dark. A [web build](running-ngfxe.md#the-web-app) of your
clone shows it among the built-in packages.

## 8. The README and the attribution

Each package has a `README.md` beside it, as the built-in ones do: the phone and its looks, each picture's source and
terms, and how the pictures were made and the displays, frames, scales, keys and lights measured. A pack leaves it out.

The assets' `ATTRIBUTION.tsv` has a row per picture, made from the manifests: regenerate it with
`cargo xtask assets attribution`, never by hand, and commit it with the package. To make the skin a phone's default,
its product's `default_skin` names it (`rh-20/grey`: the package, then the look;
[adding a phone](adding-a-phone.md#skin-limitations-checks)).

## 9. Submit it

Open a pull request to the assets repository with the package's folder and `ATTRIBUTION.tsv`, and link the original
photograph in its description (its source, and its archived copy where it was published), so it can be kept with the
other originals. Once it has landed, a pull request to ngfxe moves `modules/ngfxe-assets` to it, with the product's
`default_skin` if that changes.

A reviewer runs the checks of [step 7](#7-check-it-and-see-it) with the originals at hand,
`cargo xtask skins fit --only <package> --score` and the gate (`cargo xtask validate`), and looks at the phone in the
app: the cutout's edge on light and dark, the screen in its glass, every key's highlight on its cap.

## Correcting a built-in skin

A built-in skin whose outlines sit a little off is corrected in [the skin editor](skin-editor.md) and written back over
the built-in package with one command; its pictures stay as they are.

1. On the skin's card, *Edit*. Correct the outlines and placements, then *Save a copy…*: a built-in package is never
   saved over, so the corrections become one of your own skins.
2. In the editor's ⋯ menu, *Export…* the copy, a `.ngfxe-skin`.
3. In an ngfxe checkout, see what it would change, then take it:

   ```sh
   cargo xtask skins take rh-20-copy.ngfxe-skin --dry-run
   cargo xtask skins take rh-20-copy.ngfxe-skin
   ```

   The command finds the built-in by its pictures, byte for byte (or `--as rh-20`). It takes the looks (outlines,
   keys, caps, displays, lights, poses and moves) and a changed description, keeps the built-in's id, title, phones and
   every picture's credit, terms, licence and sources, and raises the version by one. A changed, added or removed
   picture is refused: pictures go through [the licence rule](../formats/skin.md#pictures) and
   [step 8](#8-the-readme-and-the-attribution). Before writing, it holds the package to `cargo xtask skins check`,
   updating the fit list's outlines below the threshold and naming each one that joins or leaves it; then it
   regenerates `ATTRIBUTION.tsv` and the skins' tap cases (`skin-cases.json`, as `cargo xtask gen ts` does). An export
   with nothing changed writes nothing.
4. Review the diff in `modules/ngfxe-assets` and in ngfxe: each changed outline, the version, the fit list. Where an
   outline joins or leaves the fit list, say why in the package's README (its Keys section). Then submit both as
   [step 9](#9-submit-it) says.

## A worked example: the 6220 in dark grey

The package `rh-20`'s look `grey` is one front view made as above:

- The picture: Nokia's press photo of the 6220 from the front, a 624 × 1020 JPEG, with two archived captures (the
  archive's digest of each is the file's SHA-1).
- The cutout: a pure white ground, `tolerance` 8, `band` 3 (the white-to-phone ramp is 1 to 2 pixels wide): every
  default, `"cutout": {}`.
- Frame and scale: the phone's outline (99..504, 38..972) and 16 pixels round it, `[83, 22, 437, 966]`; 934 pixels
  for its published 107 mm, `8.73`.
- The screen: the glass's edges at 183.25, 427.39, 216.45 and 462.19, rounded outward to `[183, 216, 245, 247]`, in
  the 128 × 128 display's proportions.
- The keys: 23 outlines (the soft keys, Send and End, the four directions, the twelve keypad keys, and the volume and
  power keys placed by name); the four-way key a cap cut along its diagonals.
