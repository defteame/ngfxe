<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-skin

Phone skins as self-describing packages: the `ngfxe.skin/5` format, its checks, outlines as rings, hit-testing, the
`.ngfxe-skin` zip and the pictures decoded; for the tools that make packages, the cutout, key outlines fitted to the
pictures and outlines brought in from SVG. Layer `app-lib`, host-free (bytes in, packages and words out); the apps'
shell and driver, the desktop's build script, the command line (`ngfxe skin`) and xtask (`cargo xtask skins`) use it. No
machine reads a skin.

A package is a folder or an `<id>.ngfxe-skin` zip with a `skin.json` manifest
([the format](../../../../../docs/formats/skin.md)) holding the looks of the phones it fits: a picture look's views, a
generic look's colours, a model look (named, not drawn). Skins and the machine meet only in the face's names: its
displays, keys, lights and poses (`Device`).

- `v5`: the format: a package of looks, each picture with its own rights, read by hand from its JSON (unknown fields and
  earlier schemas refused), written as canonical text, checked, and held to a phone's face (`Package::fit`); `Folder`,
  a package's folder or zip with its files, an original kept outside it by SHA-256 and size; an SVG picture held to
  the static profile (`v5::svg`); a view's outlines exported to and imported from an SVG drawing, only named items
  changing.
- `ring`: an outline of corners, rounded corners and curve points with handles, in hundredths of a pixel; read in
  either spelling, written in its canonical one, drawn as lines and cubics (+ − × ÷ and √ alone, so every build draws
  alike), with its SVG path data, chord ring, hit test and the test of validity.
- `convert`: outlines made rings by closed-form routes: SVG's path data and basic shapes (a fillet between two
  straight sides a rounded corner, any other arc cubics).
- `check`, `device`, `geom`, `image`: what is wrong with a package (`Report`), each line pointing where it is about;
  what a skin is fitted to (`Device`); the plane arithmetic the check, the cutout and the fit share; a picture's format
  and size from its header.
- `picture` (feature `picture`): JPEG, PNG, WebP and uncompressed TIFF decoded (CMYK through its ICC profile), a PNG or
  lossless WebP written. The web modules never carry the decoders.
- `cutout`, `fit` (feature `make`, for the tools): a photo on a plain ground cut out by its picture's recipe, and key
  outlines fitted to its edges. The fit's mirror frame of a keypad (`fit::symmetry::view_frame`) is also found from
  stored outlines; the skin editor's page ports it, held to it by the frames `cargo xtask gen ts` writes into the skin
  cases.

`tests/fixtures/drawn-phone/` is the tests' own picture package, a phone drawn in code; its ignored test
`write_the_drawn_package` (`cargo test -p ngfxe-skin --features make --test drawn -- --ignored`) writes it again.

## Sources

The decoders are libraries (`zune-jpeg`, `png`, `image-webp`); the TIFF reader and the ICC conversion are the crate's
own, written from TIFF 6.0 and the ICC.1 v2 specification. An SVG picture is read with an XML reader (`quick-xml`); the
profile it is held to is the format's own (SVG 2's elements and attributes, a static subset of them), and the import
reads SVG's path data and basic shapes.

Design: [phone skins](../../../../../docs/architecture/apps.md#phone-skins) and
[adding a skin](../../../../../docs/guide/adding-a-skin.md).
