<!-- SPDX-License-Identifier: MPL-2.0 -->

# Adding a skin

This page takes a skin from a photograph or a drawing to a package ngfxe ships. It is for contributors.

A skin shows a phone in the app: a picture of it with its screen, keys and lights placed on it
([phone skins](../architecture/apps.md#phone-skins)). A skin is a package: a folder with a manifest, `skin.json`, whose
fields are [the skin format](../formats/skin.md)'s. `ngfxe-skin` reads, writes and checks the format, and is its
definition. The JSON Schema `schemas/ngfxe.skin-5.schema.json` describes the manifest's form.

A package ngfxe ships is a folder `skins/<package>/` of the assets repository, mounted at `modules/ngfxe-assets/`. It
holds `skin.json`, a `README.md` and the pictures the app draws, nothing else.

To draw and correct outlines in the app, see [the skin editor](skin-editor.md).

On this page:

- [What you need](#what-you-need)
- The steps:
  1. [Choose the picture](#1-choose-the-picture)
  2. [Start the package](#2-start-the-package)
  3. [Frame, scale and screen](#3-frame-scale-and-screen)
  4. [Cut the phone out](#4-cut-the-phone-out)
  5. [The keys](#5-the-keys)
  6. [Lights](#6-lights), then [phones that open](#phones-that-open)
  7. [Check it, and see it](#7-check-it-and-see-it)
  8. [The README and the attribution](#8-the-readme-and-the-attribution)
  9. [Submit it](#9-submit-it)
- [Correcting a built-in skin](#correcting-a-built-in-skin)
- [A worked example: the 6220 in dark grey](#a-worked-example-the-6220-in-dark-grey)

## What you need

- A clone with its submodules ([getting the code](running-ngfxe.md#getting-the-code)).
- Rust.
- Node.js, to see the skin in the web app. [The web app](running-ngfxe.md#the-web-app) says how to build and start it.
- The command line, `ngfxe`, built with `cargo build --release -p ngfxe-cli --features tiku,wd2,upp-omap1`.
  [The command line](running-ngfxe.md#the-command-line) gives the program's path.
- A phone ngfxe runs. A skin names its product (`RH-20`), and its displays, keys, lights and poses by that phone's
  face: `main`, `lsk`, `5`, `power`, `grip.upper-left`, `open`. The checks refuse a wrong name and list the phone's
  names. To see the skin on a running phone, [the firmware you bring](running-ngfxe.md#the-firmware-you-bring) says
  what ngfxe builds its flash image from.

## 1. Choose the picture

A good photograph:

- shows one side of the phone, square on and whole;
- is on a plain ground (white is best);
- is evenly lit;
- has the display and every key's edge sharp.

A front view is the minimum. A back or a side is another view of the same look, and each colour of the phone is a
look of its own. A phone that opens has views of each pose ([phones that open](#phones-that-open)).

A skin may also be drawn: an SVG picture, saved as plain SVG and sized in the picture pixels its outlines use
([SVG pictures](../formats/skin.md#svg-pictures)). An SVG picture has no original and no cutout, and the fit does not
run on it. For a drawn skin, skip [step 4](#4-cut-the-phone-out) and [the fit in step 5](#the-fit).

### Rights

Each picture records its rights by [the licence rule](../formats/skin.md#pictures).

A press photograph, as the built-in packages use, ships only in a built-in package
([`skin-photographs`](../decisions.md#skin-photographs)). The picture is the phone cut out of it. It is changed further
only where the phone's own look needs it, for example to show the keypad with its light off, or its frame's shade on
the screen ([`shade`](../formats/skin.md#shade)). Its `credit` and the package's README then say what was changed and
from which picture. The manifest records:

- its `credit`, with its year (`Nokia press image, 2003`);
- its `terms`, word for word, or `Not known: …` and why;
- its `sources`: `url`, where it was published, and `archive`, an archived copy such as a
  [Wayback Machine](https://web.archive.org) capture.

The full-size photograph is never committed. The view's `original` names it, with its SHA-256 and pixel size
([`skin-cutouts`](../decisions.md#skin-cutouts)).

Any other picture, your own photograph or drawing among them, needs a licence that allows redistribution
([`skin-licensed-pictures`](../decisions.md#skin-licensed-pictures)). The licence is named by its
[SPDX](https://spdx.org/licenses/) identifier (`CC-BY-4.0`). The picture also needs its `credit` and at least one
source.

## 2. Start the package

Make the package outside the repositories, in a folder named by its id: the model's type designator in lower case
(`rh-20`). Keep the original photograph in another folder, which the tools take as `--originals`.

Once the picture is cut and the keys have first outlines ([step 5](#5-the-keys)), move the package into
`modules/ngfxe-assets/skins/`. Every build of ngfxe reads the packages there, and fails on one that is not right.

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

Here `keys` is cut short to one key, and the check refuses the cap while `up`, `right`, `down` or `left` has no entry
of its own in `keys`.

About the file:

- Coordinates are the picture's pixels. A box is `[x, y, width, height]`. An outline is a list of points
  ([outlines](../formats/skin.md#outlines)): `[x, y]` a corner, `[x, y, r]` a rounded corner, or a curve point with
  handles.
- `description` is the package's only free text.
- An original kept outside the package gives its `sha256` and `size`. The checks hold the file to them when it is at
  hand.
- A picture's own hash and size are computed, never written.
- `skin.json` takes no `$schema` key. To have your editor check it, map the schema in the editor's settings. In
  [VS Code](https://code.visualstudio.com):

  ```json
  "json.schemas": [{ "fileMatch": ["**/skins/*/skin.json"], "url": "./schemas/ngfxe.skin-5.schema.json" }]
  ```

- The tools write `skin.json` in its [canonical text](../formats/skin.md#reading-and-writing). A built-in package's
  manifest must be that text, byte for byte.

## 3. Frame, scale and screen

- `frame`: what a window shows, the phone's outline on the ground and about 16 pixels of ground round it.
  The cards of the start page and of the Skins page fit the picture by it. One that is wider than it is high stands up
  on a card, turned a quarter.
- `scale`: picture pixels per millimetre of the phone. It is the phone's length on the picture over its published
  length: 934 pixels for 107 mm is `8.73`. It gives the phone its real size on screen.
- `screens`: where a display of the face is drawn (`main`, or `sub` on a phone with a second). That is the display's
  glass with its edges rounded outward, in the display's proportions within 2 %. The 8310's dots are taller than wide,
  so its 84 × 48 fill 4:3. `rotate` (0, 90, 180, 270) turns a display shown turned in that view.

## 4. Cut the phone out

From the folder that holds the package's folder:

```sh
ngfxe skin cutout rh-20 --originals <folder of the original>
```

This makes each raster view's transparent picture from its original, by the view's
[`cutout` recipe](../formats/skin.md#cutout). The recipe gives:

- the ground's colour;
- how far a pixel may be from it and still be ground (`tolerance`);
- the edge's width (`band`), whose pixels take their opacity from their colour so no halo remains;
- any holes besides the screens, which are always cut through.

`"cutout": {}` takes every default.

Look at the result over a dark and a light ground, adjust the recipe and run it again.

A built-in picture is a lossless WebP with an alpha channel, at most 4,096 pixels long. `reduce` shrinks a larger
original first.

A lossless optimiser, such as [libwebp](https://developers.google.com/speed/webp)'s `cwebp -lossless -z 9 -exact`,
may shrink the file afterwards. The checks hold its pixels, not its bytes.

## 5. The keys

Each key the picture shows is an entry of the view's `keys`: the face's name of the key and its `outline`. The
outline is the key cap's face, which is also where a click or a tap presses it.

Keys on one piece, such as a rocker or a navigation key's directions, are a cap in `caps`: its keys, its outline, and
the hole another key sits in ([the fields](../formats/skin.md#keys)). Each key of a cap has its own entry in `keys`
too.

### First outlines

1. Give each key a rough outline (four corners are enough).
2. Keep each inside its cap and clear of the others. Two keys that share a pixel are refused.
3. Give each cap a rough outline too.
4. Check the package:

   ```sh
   ngfxe skin check rh-20 --originals <folder of the original>
   ```

   It says *valid*, or *NOT valid* with each error, and the phones the skin fits. Its notes add the phone's keys the
   skin does not place (the charger, the headset), which the menu offers.

Keys traced over the picture in a vector editor are imported by their names
([outlines from SVG](../formats/skin.md#outlines-from-svg)):

- a shape named `key-5` becomes key 5's outline;
- `cap-up_right_down_left` becomes that cap's outline;
- `screen-main` becomes the main screen's box.

With the command line:

```sh
ngfxe skin export-svg rh-20 grey/front grey-front.svg   # the view's outlines, to trace and correct over the picture
ngfxe skin import-svg rh-20 grey/front grey-front.svg   # read back by their names into skin.json
```

[The skin editor](skin-editor.md) draws and corrects outlines on the picture itself: the Pen's quick polygons, rounded
corners, bent sides, mirror mode, *Place* from the structure, the check's findings and outlines to and from SVG.

### The fit

Once the package is valid, move the folder to `modules/ngfxe-assets/skins/rh-20/`. Then let the fit put each outline
of a photograph on its cap's edge:

```sh
cargo xtask skins fit --only rh-20 --score            # each outline's score against the caps' edges
cargo xtask skins fit --only rh-20 --write            # the fitted outlines written into skin.json
cargo xtask skins fit --only rh-20 --report fit.json  # every score and point, before and after
```

The fit moves each outline onto its cap's edge, finds the keypad's centre line, and fits each pair of keys that mirror
each other as one shape. It prints how much of each outline lies on its edge before and after. It ends with
`skins fit: 0 outline(s) below the threshold after the fit`.

Notes:

- A side key, which a front picture shows only as a rim, is placed by its name, not traced. The fit leaves it.
- A key the fit cannot place keeps its first outline (*its cap could not be cut: kept*). Draw it by hand and mark it
  `"pinned": true`. The fit never moves a pinned outline, and the check does not hold it to the threshold
  ([`pinned`](../formats/skin.md#caps)).
- The check refuses any other outline below the threshold, apart from the keys of a cap, unless it is listed as `low`
  in the assets repository's `skins/fit-list.yaml` ([the built-in packages](../formats/skin.md#the-built-in-packages)).
  The commit that lists it says why.

## 6. Lights

Where the picture shows the phone's lights (the 3220's grips, the 5140's torch), each is an entry of the view's
`lights`. An entry gives:

- the face's light or group id (`grip.upper-left`);
- its outline, on the phone and not on the ground beside it;
- how far it glows (`glow`, up to 64 picture pixels).

The keypad's light needs no entry. It glows on the outlined keys ([the fields](../formats/skin.md#lights)).

Where a light changes more than a glow can show, as the 8310's does, which shines through the cover round its keys, its
entry brings a picture of its own (`lit`): the phone with that light on, of the size of the view's picture, transparent
wherever the light changes nothing. The view's picture then shows the light off. The app fades the light's picture in
over it by the light's level, and draws no glow. The `lit` picture records its rights as the view's does.

## Phones that open

A clamshell, a swivel or a communicator has a view of each pose. Each view:

- names its `pose` (`closed`, `open`, by the face's names), or the poses it shows, as a back that looks the same open
  and closed does;
- gives its `scale`, so the poses line up;
- places what that pose shows. A closed clamshell's front places its sub display and side keys, and its open front
  the main display and the keypad.

A view's `moves` change the pose when grabbed. Each leads to a pose the view does not show
([poses and moves](../formats/skin.md#poses-and-moves)).

## 7. Check it, and see it

To check it:

```sh
ngfxe skin check modules/ngfxe-assets/skins/rh-20 --originals <folder of the original>
cargo xtask skins schema
cargo xtask skins check
```

What each does:

- `ngfxe skin check` checks any package, a folder or a `.ngfxe-skin` ([its rules](../formats/skin.md#the-check)),
  and fits it to the phones it names.
- `cargo xtask skins schema` holds the schema to the reader and the format page.
- `cargo xtask skins check` adds [the built-in packages' rules](../formats/skin.md#the-built-in-packages) and every
  product's default skin. With `--originals <folder>` (the originals under `skins/<package>/` in it, or anywhere in it
  under another name: they are found by their SHA-256), it also makes each view again from its original.

To see it:

1. Pack it, which checks it first:

   ```sh
   ngfxe skin pack modules/ngfxe-assets/skins/rh-20 --no-originals --out rh-20.ngfxe-skin
   ```

2. Drop the `.ngfxe-skin` on a running app, or import it with *Skin editor* in the bar of *All phones*. An app refuses a
   package whose id is a built-in skin's, such as `rh-20`.
3. Choose it in *View › Look*.
4. Hover and press every key, in light and dark.

A [web build](running-ngfxe.md#the-web-app) of your clone shows it among the built-in packages.

## 8. The README and the attribution

Each package has a `README.md` beside it, as the built-in ones do. It says:

- the phone and its looks;
- each picture's source and terms;
- how the pictures were made, and how the displays, frames, scales, keys and lights were measured.

A pack leaves it out.

The assets' `ATTRIBUTION.yaml` has an entry per picture, made from the manifests. Regenerate it with
`cargo xtask assets attribution`, never by hand, and commit it with the package.

To make the skin a phone's default, its product's `default_skin` names it
([adding a phone](adding-a-phone.md#skin-limitations-checks)). The name is the package, then the look: `rh-20/grey`.

## 9. Submit it

1. Open a pull request to the assets repository with the package's folder and `ATTRIBUTION.yaml`.
2. Link the original photograph in the pull request's description (its source, and its archived copy where it was
   published), so it can be kept with the other originals.

Once the assets' pull request has landed, a pull request to ngfxe moves `modules/ngfxe-assets` to it, with the
product's `default_skin` if that changes.

A reviewer runs:

- the checks of [step 7](#7-check-it-and-see-it), with the originals at hand;
- `cargo xtask skins fit --only <package> --score`;
- the gate (`cargo xtask validate`).

The reviewer also looks at the phone in the app: the cutout's edge on light and dark, the screen in its glass, every
key's highlight on its cap.

## Correcting a built-in skin

A built-in skin whose outlines sit a little off is corrected in [the skin editor](skin-editor.md). One command then
writes it back over the built-in package. Its pictures stay as they are.

1. On the skin's card, choose *Edit*.
2. Correct the outlines and placements.
3. Choose *Save a copy…*. A built-in package is never saved over, so the corrections become one of your own skins.
4. In the editor's ⋯ menu, choose *Export…* to export the copy, a `.ngfxe-skin`.
5. In an ngfxe checkout, see what it would change, then take it:

   ```sh
   cargo xtask skins take rh-20-copy.ngfxe-skin --dry-run
   cargo xtask skins take rh-20-copy.ngfxe-skin
   ```

6. Review the diff in `modules/ngfxe-assets` and in ngfxe: each changed outline, the version, the fit list.
7. Where an outline joins or leaves the fit list, say why in the package's README (its Keys section).
8. Submit both as [step 9](#9-submit-it) says.

What `cargo xtask skins take` does:

- It finds the built-in by its pictures, byte for byte (or `--as rh-20`).
- It takes the looks (outlines, keys, caps, displays, lights, poses and moves) and a changed description.
- It keeps the built-in's id, title, phones and every picture's credit, terms, licence and sources.
- It raises the version by one.
- A changed, added or removed picture is refused. Pictures go through [the licence rule](../formats/skin.md#pictures)
  and the page's [step 8, the README and the attribution](#8-the-readme-and-the-attribution).
- Before writing, it holds the package to `cargo xtask skins check`, updating the fit list's outlines below the
  threshold and naming each one that joins or leaves it.
- Then it regenerates `ATTRIBUTION.yaml` and the skins' tap cases (`skin-cases/`, as `cargo xtask gen ts` does).
- An export with nothing changed writes nothing.

## A worked example: the 6220 in dark grey

The package `rh-20`'s look `grey` is one front view made as above:

- The picture: Nokia's press photo of the 6220 from the front, a 624 × 1020 JPEG, with two archived captures (the
  archive's digest of each is the file's SHA-1).
- The cutout: `band` 1 and four `holes`. With the defaults (`{}`: a pure white ground, `tolerance` 8, `band` 3) a thin
  light line stays along the top and the sides, because the phone's dark rim ends in pixels that are half white ground.
  So the ground is cut along the phone's edge instead, 1.6 pixels inside the photo's, with four outlines: above, right,
  below and left.
- The frame: the phone's outline (99..504, 38..972) and 16 pixels round it, `[83, 22, 437, 966]`.
- The scale: 934 pixels for its published 107 mm, `8.73`.
- The screen: the glass's edges at 183.25, 427.39, 216.45 and 462.19, rounded outward to `[183, 216, 245, 247]`, in
  the 130 × 130 glass's proportions.
- The keys: 23 outlines (the soft keys, Send and End, the four directions, the twelve keypad keys, and the volume and
  power keys placed by name). The four-way key is a cap cut along its diagonals.
