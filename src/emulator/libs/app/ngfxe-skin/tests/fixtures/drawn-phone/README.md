<!-- SPDX-License-Identifier: MPL-2.0 -->

# drawn-phone — the tests' own picture package

A fictitious phone the ngfxe project drew, as an `ngfxe.skin/5` package fitting the RH-20: one picture look, `main`, of
one front view. Nothing in it is Nokia's. `tests/drawn.rs` draws it and holds these files to the drawing.

- `skin.json`: the manifest, in its canonical text; each key a ring of four corners.
- `main-front.webp`: the drawing cut out of its white ground by the picture's recipe, a lossless WebP with an alpha
  channel.
- The original, `main-front-original.png`, is kept outside the package, in `../drawn-phone-originals/`, as a built-in
  package's original is kept outside the repository; the manifest records it by its SHA-256 and pixel size.
