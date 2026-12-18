// SPDX-License-Identifier: MPL-2.0

//! A monochrome display painted as a person sees it: the phone's black and white cells in the shape and the colours of
//! its glass ([`FaceGlass`], whose two rules it keeps: a cell's height and a colour by the light), and the glass round
//! them, as far as the page asks. Only an app draws it; a replay, a snapshot, a golden and the command line keep the
//! phone's own picture, black and white, a pixel a cell.
//!
//! - **The cells.** A dark cell is ink, a clear one ground, and a grey mixes the two in linear light. Each canvas row
//!   mixes the rows of cells it covers by how much it covers of each: where a cell is a whole number of canvas pixels
//!   high that is one of them, and where it is not, every row of the phone's still has the same weight.
//! - **The margin** round them is ground.
//! - **With the phone off**, or before its first picture, every cell is clear: the empty glass, unlit.
//!
//! That is the flat painting ([`Painter::paint`]). [`Painter::paint_detailed`] paints the same cells with what shows in
//! the glass from near (`detail`), as strongly as asked ([`Painter::strength`]).

use ngfxe_app_model::options::LCD_STRENGTH;
use ngfxe_app_proto::glass::{FaceGlass, encoded};

use super::{MAX_SCALE, Picture};

mod detail;

use detail::Detailed;

/// A cell's picture: the colour of each share of ink, from none (the ground) to all (the ink), as RGBA.
type Shades = [[u8; 4]; 256];

/// Paints one display's glass (module head). It keeps the shades of the light it last painted by.
#[derive(Clone, Debug)]
pub struct Painter {
    glass: FaceGlass,
    /// The light `shades` are of, percent; none made yet.
    light: Option<u8>,
    shades: Box<Shades>,
    /// How strongly what shows from near is drawn, percent of the glass's own values.
    strength: u32,
    /// The same glass with what shows in it from near, from the first time that is asked for.
    detailed: Option<Box<Detailed>>,
}

impl Painter {
    /// The painter of `glass`.
    #[must_use]
    pub fn new(glass: FaceGlass) -> Painter {
        Painter {
            glass,
            light: None,
            shades: Box::new([[u8::MAX; 4]; 256]),
            strength: LCD_STRENGTH,
            detailed: None,
        }
    }

    /// From now on, what shows from near is drawn `strength` percent as strong as the glass's own values have it
    /// (`ngfxe_app_model::options::PhoneOptions::lcd_strength`); a new painter draws it by those.
    pub fn strength(&mut self, strength: u32) {
        self.strength = strength;
    }

    /// The glass it paints.
    #[must_use]
    pub fn glass(&self) -> &FaceGlass {
        &self.glass
    }

    /// Makes the shades at a light of `light` percent, unless they are.
    fn light(&mut self, light: u8) {
        if self.light == Some(light) {
            return;
        }
        let (ground, ink) = (self.glass.ground_light(light), self.glass.ink_light(light));
        for (dark, shade) in (0u8..=u8::MAX).zip(self.shades.iter_mut()) {
            let dark = f64::from(dark) / 255.0;
            for c in 0..3 {
                shade[c] = encoded(ground[c] * (1.0 - dark) + ink[c] * dark);
            }
        }
        self.light = Some(light);
    }

    /// The phone's picture `rgb` (`w × h × 3`, black and white, row-major; none: the empty glass) into `out`, `scale`
    /// (1 to [`MAX_SCALE`]) canvas pixels a cell across, `margin` canvas pixels of glass round the cells on every side,
    /// at a light of `light` percent. False when `rgb` is not `w × h × 3` bytes long (`out` then untouched).
    pub fn paint(
        &mut self,
        rgb: Option<&[u8]>,
        [w, h]: [u16; 2],
        scale: u32,
        margin: u32,
        light: u8,
        out: &mut Picture,
    ) -> bool {
        let (cols, rows) = (usize::from(w), usize::from(h));
        if rgb.is_some_and(|rgb| rgb.len() != cols * rows * 3) {
            return false;
        }
        let scale = scale.clamp(1, MAX_SCALE);
        let (n, high, margin) = (scale as usize, self.glass.rows(h, scale) as usize, margin as usize);
        self.light(light);
        let shades = &self.shades;
        let (across, down) = (cols * n + 2 * margin, high + 2 * margin);
        out.width = across as u32;
        out.height = down as u32;
        out.rgba.clear();
        out.rgba.resize(across * down * 4, 0);
        for px in out.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&shades[0]);
        }
        let Some(rgb) = rgb else {
            return true;
        };
        let dark = |row: usize, col: usize| usize::from(u8::MAX - rgb[(row * cols + col) * 3 + 1]);
        let mut above = None;
        for y in 0..high {
            // the rows of cells this canvas row covers: `here` parts of `rows` of the first, the rest of the next
            let first = y * rows / high;
            let here = ((y + 1) * rows).min((first + 1) * high) - y * rows;
            let at = ((margin + y) * across + margin) * 4;
            if above == Some((first, here)) {
                out.rgba
                    .copy_within(at - across * 4..(at - across * 4) + cols * n * 4, at);
                continue;
            }
            above = Some((first, here));
            for (col, cell) in out.rgba[at..at + cols * n * 4].chunks_exact_mut(n * 4).enumerate() {
                let next = if here == rows {
                    0
                } else {
                    dark(first + 1, col) * (rows - here)
                };
                let shade = &shades[((dark(first, col) * here + next + rows / 2) / rows).min(255)];
                for px in cell.chunks_exact_mut(4) {
                    px.copy_from_slice(shade);
                }
            }
        }
        true
    }

    /// As [`Painter::paint`], with the lines between the cells, their shadow and the glass's grain. False for a display
    /// without a cell too.
    pub fn paint_detailed(
        &mut self,
        rgb: Option<&[u8]>,
        [w, h]: [u16; 2],
        scale: u32,
        margin: u32,
        light: u8,
        out: &mut Picture,
    ) -> bool {
        let cells = [usize::from(w), usize::from(h)];
        if cells.contains(&0) || rgb.is_some_and(|rgb| rgb.len() != cells[0] * cells[1] * 3) {
            return false;
        }
        let dark: Option<Vec<u8>> = rgb.map(|rgb| rgb.chunks_exact(3).map(|px| u8::MAX - px[1]).collect());
        let size = (cells, scale.clamp(1, MAX_SCALE), margin as usize);
        self.detailed
            .get_or_insert_with(|| Box::new(Detailed::new(self.glass)))
            .paint(dark.as_deref(), size, self.strength, light, out);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_app_proto::glass::GlassDetail;

    const GLASS: FaceGlass = FaceGlass {
        pitch: [320, 420],
        round: [1300, 1900, 800, 500],
        ground: [155, 167, 156],
        ink: [41, 47, 47],
        ground_lit: [217, 225, 244],
        ink_lit: [42, 40, 74],
        detail: GlassDetail {
            line: [12, 12],
            shadow: [75, 140],
            blur: 100,
            dark: 75,
            own_light: 40,
            clear: 60,
            grain: 30,
            grain_light: 53,
        },
    };

    /// A picture of `w × h` cells, those `dark` names dark.
    fn cells([w, h]: [u16; 2], dark: impl Fn(u16, u16) -> bool) -> Vec<u8> {
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| [if dark(x, y) { 0 } else { u8::MAX }; 3])
            .collect()
    }

    fn painted(rgb: Option<&[u8]>, size: [u16; 2], scale: u32, margin: u32, light: u8) -> Picture {
        let mut p = Picture::default();
        assert!(Painter::new(GLASS).paint(rgb, size, scale, margin, light, &mut p));
        assert_eq!(p.rgba.len(), (p.width * p.height * 4) as usize);
        assert!(
            p.rgba.chunks_exact(4).all(|px| px[3] == u8::MAX),
            "no pixel is see-through"
        );
        p
    }

    fn at(p: &Picture, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * p.width + x) * 4) as usize;
        [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
    }

    /// Unlit, half lit and lit, a clear cell is the ground of that light and a dark one its ink; the empty glass is all
    /// ground.
    #[test]
    fn the_cells_are_ground_and_ink_at_their_light() {
        let checked = cells([4, 2], |x, y| (x + y) % 2 == 1);
        for scale in 1..=MAX_SCALE {
            for (light, ground, ink) in [
                (0, GLASS.ground, GLASS.ink),
                (50, GLASS.ground_at(50), GLASS.ink_light(50).map(encoded)),
                (100, GLASS.ground_lit, GLASS.ink_lit),
            ] {
                let p = painted(Some(&checked), [4, 2], scale, 0, light);
                assert_eq!((p.width, p.height), (4 * scale, GLASS.rows(2, scale)));
                assert_eq!(at(&p, 0, 0), ground, "scale {scale}, light {light}");
                assert_eq!(at(&p, scale, 0), ink, "scale {scale}, light {light}");
                let empty = painted(None, [4, 2], scale, 0, light);
                assert!(
                    empty.rgba.chunks_exact(4).all(|px| px[..3] == ground),
                    "scale {scale}, light {light}"
                );
            }
        }
    }

    /// The glass round the cells: ground on every side, the cells in the middle as they are without it.
    #[test]
    fn the_margin_is_ground_round_the_same_cells() {
        let size = [5, 48];
        let some = cells(size, |x, y| (x * 7 + y * 3) % 4 == 0);
        for scale in 1..=MAX_SCALE {
            let bare = painted(Some(&some), size, scale, 0, 40);
            let margin = 2 * scale + 1;
            let p = painted(Some(&some), size, scale, margin, 40);
            assert_eq!(
                (p.width, p.height),
                (bare.width + 2 * margin, bare.height + 2 * margin),
                "scale {scale}"
            );
            for y in 0..p.height {
                for x in 0..p.width {
                    let inside =
                        (margin..margin + bare.width).contains(&x) && (margin..margin + bare.height).contains(&y);
                    let want = if inside {
                        at(&bare, x - margin, y - margin)
                    } else {
                        GLASS.ground_at(40)
                    };
                    assert_eq!(at(&p, x, y), want, "scale {scale} at {x}, {y}");
                }
            }
        }
    }

    /// Wherever it falls on the canvas, a dark row of the phone's leaves the same ink: at a scale whose cells are whole
    /// and at one whose are not.
    #[test]
    fn every_row_has_the_same_weight() {
        for scale in 1..=MAX_SCALE {
            // the share of ink in a painted pixel, back from its colour
            let mut painter = Painter::new(GLASS);
            let mut p = Picture::default();
            let weights: Vec<u32> = (0..48)
                .map(|dark| {
                    let rgb = cells([1, 48], |_, y| y == dark);
                    assert!(painter.paint(Some(&rgb), [1, 48], scale, 0, 100, &mut p));
                    (0..p.height)
                        .map(|y| {
                            let px = at(&p, 0, y);
                            let shade = painter.shades.iter().position(|s| s[..3] == px);
                            u32::try_from(shade.expect("one of its shades")).expect("at most 255")
                        })
                        .sum()
                })
                .collect();
            let (least, most) = (weights.iter().min().unwrap(), weights.iter().max().unwrap());
            // a shade or two of rounding in each canvas row it touches
            assert!((most - least) * 50 <= *most, "scale {scale}: {least} to {most}");
        }
    }

    #[test]
    fn a_short_picture_is_refused() {
        let mut p = Picture::default();
        assert!(!Painter::new(GLASS).paint(Some(&[0; 5]), [2, 1], 1, 0, 100, &mut p));
        assert!(!Painter::new(GLASS).paint_detailed(Some(&[0; 5]), [2, 1], 1, 0, 100, &mut p));
        assert!(!Painter::new(GLASS).paint_detailed(None, [0, 1], 1, 0, 100, &mut p));
        assert_eq!(p, Picture::default());
    }
}
