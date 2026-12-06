// SPDX-License-Identifier: MPL-2.0

//! An SVG picture held to the format's static profile (`docs/formats/skin.md#svg-pictures`): a view's picture whose
//! file ends `.svg` goes here from a [`Folder`](super::Folder)'s check, and the app runs the same code, so the answer
//! is the same everywhere. The profile makes the drawing safe and static; how it looks is not checked.
//!
//! The profile. An SVG picture is a static drawing: UTF-8 XML of at most [`MAX_SVG_BYTES`](super::MAX_SVG_BYTES),
//! with no document type, entity or processing instruction, at most [`MAX_ELEMENTS`] elements nested at most
//! [`MAX_DEPTH`] deep, all of SVG's namespace (with `xlink:href` and `xml:space`); its root
//! `<svg viewBox="0 0 W H" width="W" height="H">`, W and H whole from 1 to [`MAX_SIDE_PIXELS`](super::MAX_SIDE_PIXELS);
//! its elements and attributes from the profile's lists (no `script`, no event attribute, no `foreignObject`, no
//! animation, no text, no filter); its references to elements of the same file alone (`#id`, `url(#id)`), every one
//! there and no `use` nesting deeper than [`MAX_USE_DEPTH`] or in a circle, but an `image`'s, which embeds a PNG, JPEG
//! or WebP picture as a `data:` URL; its CSS setting paint and look alone, with no at-rule. One user unit is one
//! picture pixel.
//!
//! One answer everywhere. The file is read with an XML reader (`quick-xml`) and held to these rules alone, with no
//! arithmetic beyond reading the root's numbers, so the native and the web builds decide alike. A page draws an SVG
//! picture as an image (`<img>`), never in its own document.
//!
//! Outlines to and from SVG: a view's outlines are exported as an SVG drawing ([`export`](fn@export)) and imported from
//! one ([`import`](fn@import)): shapes named by the face's names (`key-5`, `cap-up_down`, `screen-main`, `light-torch`,
//! `move-open`, `hole-1`) become ordinary outlines of the view through the converter's import routes, each held to the
//! ring's test; only the named items change, and nothing is guessed. The skin stays the only place outlines live: no
//! runtime reader parses SVG geometry.

mod css;
mod export;
mod import;
mod names;
mod rules;
mod transform;
mod walk;
mod xml;

pub use export::{Exported, export, path_data};
pub use import::{Imported, Outcome, Row, Unknown, find_view, import, picture_size};

/// The most elements an SVG picture holds.
pub const MAX_ELEMENTS: usize = 50_000;

/// The deepest an element of an SVG picture nests: the root is 1 deep.
pub const MAX_DEPTH: usize = 64;

/// The most `use` references nest inside one another.
pub const MAX_USE_DEPTH: usize = 8;

/// The SVG profile: the picture's size, `[width, height]`, its root's `viewBox` (one user unit one picture pixel); or
/// the first rule the file breaks, in words that name it ("holds a `script` element").
///
/// # Errors
/// The first rule the file breaks, in document order (references once the whole file is read), in words that follow
/// the picture's name and give the line where there is one: `holds a `script` element (line 12): an SVG picture is a
/// static drawing, with no script`.
#[inline(never)]
pub fn profile(bytes: &[u8]) -> Result<[u16; 2], String> {
    rules::check(bytes)
}

#[cfg(test)]
mod tests;
