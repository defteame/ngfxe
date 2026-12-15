// SPDX-License-Identifier: MPL-2.0

//! A monochrome display's glass as the apps show it ([`FaceGlass`]): the shape of its cells, the glass round them, its
//! colours, and the two rules every drawing of it keeps. The core paints the phone's picture by them, and the glass
//! round the cells (`ngfxe_app_driver::display`); the page lays the screen out by the first one's twin (`@ngfxe/core`'s
//! `glass.ts`, held to this file by `glass-cases.json`), and shows as much of the glass round the cells as the phone's
//! picture leaves open, or without one as much as the phone's window does ([`FaceGlass::round`]).
//!
//! - **A cell's height.** A cell is a whole number of canvas pixels wide, the display's scale. It is a whole number high
//!   too where one is within a fortieth of the cell's own shape ([`FaceGlass::cell_rows`]: 3 × 4, 6 × 8 and 7 × 9 for
//!   cells of 0.32 × 0.42 mm); else it keeps its exact share of the picture's height ([`FaceGlass::rows`]).
//! - **A colour by the light.** The glass reflects the room's light, and the phone's own light adds to that: a colour
//!   is its unlit value and its lit one mixed by the light's level, in linear light ([`FaceGlass::ground_at`]). An unlit
//!   glass is not dimmed: its unlit colours are what the room shows.
//!
//! What shows in it from near, the lines between its cells, their shadow and its grain, is [`GlassDetail`].

use serde::{Deserialize, Serialize};

/// How a monochrome display's glass looks: the shape of its cells, how far it goes on round them, the colours (sRGB) of
/// a clear and a dark one by the room's light and with the phone's own light at full, and what shows in it from near.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FaceGlass {
    /// From one cell to the next, `[across, down]`, in micrometres.
    pub pitch: [u16; 2],
    /// The glass round the cells that the phone's window shows, `[left, top, right, bottom]`, in micrometres.
    pub round: [u16; 4],
    /// A clear cell, and the glass round the cells, unlit.
    pub ground: [u8; 3],
    /// A dark cell, unlit.
    pub ink: [u8; 3],
    /// A clear cell, and the glass round the cells, with the light at full.
    pub ground_lit: [u8; 3],
    /// A dark cell, with the light at full.
    pub ink_lit: [u8; 3],
    /// What shows from near.
    pub detail: GlassDetail,
}

/// What shows in a monochrome glass from near, in whole numbers: the clear lines between its cells, the soft shadow its
/// dark cells cast on the reflector a little behind them, and the reflector's grain. All 0: flat cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GlassDetail {
    /// The clear line between one cell and the next, `[across, down]`, micrometres.
    pub line: [u16; 2],
    /// How far to the right and down a dark cell's shadow falls, micrometres.
    pub shadow: [u16; 2],
    /// How soft the shadow is: its blur's standard deviation, micrometres.
    pub blur: u16,
    /// How much of the light from above a wide shadow takes, percent.
    pub dark: u8,
    /// How much of the phone's own light falls through the cells as the room's does, and so has a part in the shadow
    /// and the grain, percent.
    pub own_light: u8,
    /// How much of the light a clear cell keeps back while the phone shows a picture, per mille: so much darker it is
    /// than the glass round the cells.
    pub clear: u16,
    /// How wide a grain is: its standard deviation, micrometres.
    pub grain: u16,
    /// How strong the grain is: the standard deviation of the light from above, in points a grain wide, per mille.
    pub grain_light: u16,
}

impl FaceGlass {
    /// A cell's width and height, neither 0.
    fn cell(&self) -> [u64; 2] {
        self.pitch.map(|v| u64::from(v.max(1)))
    }

    /// How many canvas pixels high one cell is at `scale` across, where a whole number is within a fortieth of the
    /// cell's own shape.
    #[must_use]
    pub fn cell_rows(&self, scale: u32) -> Option<u32> {
        let [w, h] = self.cell();
        let exact = u64::from(scale) * h; // in parts of 1/w of a canvas pixel
        let whole = (2 * exact + w) / (2 * w);
        (whole > 0 && exact.abs_diff(whole * w) * 40 <= exact)
            .then(|| u32::try_from(whole).ok())
            .flatten()
    }

    /// The scale to save a picture at that the page shows at `scale`: `scale` or the next above it, up to `most`, at
    /// which a cell is whole pixels high ([`FaceGlass::cell_rows`]), since a saved picture is looked at enlarged. Where
    /// there is none, the nearest below; where no scale has such cells, `scale`.
    #[must_use]
    pub fn saved_scale(&self, scale: u32, most: u32) -> u32 {
        let scale = scale.clamp(1, most.max(1));
        (scale..=most)
            .chain((1..scale).rev())
            .find(|&s| self.cell_rows(s).is_some())
            .unwrap_or(scale)
    }

    /// How many canvas pixels high `rows` rows of cells are at `scale` pixels a cell across.
    #[must_use]
    pub fn rows(&self, rows: u16, scale: u32) -> u32 {
        let [w, h] = self.cell();
        let rows = u64::from(rows);
        let high = match self.cell_rows(scale) {
            Some(cell) => rows * u64::from(cell),
            None => (2 * rows * u64::from(scale) * h + w) / (2 * w),
        };
        u32::try_from(high).unwrap_or(u32::MAX)
    }

    /// The ground at a light of `light` percent of its full: a clear cell's colour, and the glass's round the cells.
    #[must_use]
    pub fn ground_at(&self, light: u8) -> [u8; 3] {
        self.ground_light(light).map(encoded)
    }

    /// The ground at a light of `light` percent, in linear light (each channel 0 to 1).
    #[must_use]
    pub fn ground_light(&self, light: u8) -> [f64; 3] {
        added(self.ground, self.ground_lit, light)
    }

    /// The ink at a light of `light` percent, in linear light (each channel 0 to 1).
    #[must_use]
    pub fn ink_light(&self, light: u8) -> [f64; 3] {
        added(self.ink, self.ink_lit, light)
    }
}

/// The colour `unlit` with `light` percent of what turns it into `lit`, in linear light.
fn added(unlit: [u8; 3], lit: [u8; 3], light: u8) -> [f64; 3] {
    let f = f64::from(light.min(100)) / 100.0;
    core::array::from_fn(|i| linear(unlit[i]) * (1.0 - f) + linear(lit[i]) * f)
}

/// An sRGB value's light, 0 to 1 (IEC 61966-2-1).
#[must_use]
pub fn linear(v: u8) -> f64 {
    let v = f64::from(v) / 255.0;
    if v <= 0.040_45 {
        v / 12.92
    } else {
        libm::pow((v + 0.055) / 1.055, 2.4)
    }
}

/// The sRGB value of a light of 0 to 1 ([`linear`]'s inverse, to the nearest).
#[must_use]
pub fn encoded(light: f64) -> u8 {
    let v = if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * libm::pow(light, 1.0 / 2.4) - 0.055
    };
    // a share of 255, rounded: 0 to 255
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells of 0.32 × 0.42 mm, in two greys.
    const GLASS: FaceGlass = FaceGlass {
        pitch: [320, 420],
        round: [1300, 1900, 800, 500],
        ground: [155, 167, 156],
        ink: [41, 47, 47],
        ground_lit: [217, 225, 244],
        ink_lit: [42, 40, 74],
        detail: FLAT,
    };

    /// Nothing shows from near.
    const FLAT: GlassDetail = GlassDetail {
        line: [0, 0],
        shadow: [0, 0],
        blur: 0,
        dark: 0,
        own_light: 0,
        clear: 0,
        grain: 0,
        grain_light: 0,
    };

    /// 84 × 48 of them, at every scale: the cell's whole height where one is near its shape, and the picture's height,
    /// never more than a fortieth off 4:3.
    #[test]
    fn a_cell_keeps_its_shape_at_every_scale() {
        let high: Vec<(Option<u32>, u32)> = (1..=8).map(|n| (GLASS.cell_rows(n), GLASS.rows(48, n))).collect();
        assert_eq!(
            high,
            [
                (None, 63),
                (None, 126),
                (Some(4), 192),
                (None, 252),
                (None, 315),
                (Some(8), 384),
                (Some(9), 432),
                (None, 504),
            ]
        );
        for (n, (_, h)) in (1..).zip(&high) {
            let off = (f64::from(84 * n) / f64::from(*h)) / (4.0 / 3.0) - 1.0;
            assert!(off.abs() <= 0.026, "scale {n}: {off}");
        }
        // square cells are square at every scale
        let square = FaceGlass {
            pitch: [300, 300],
            ..GLASS
        };
        for n in 1..=8 {
            assert_eq!((square.cell_rows(n), square.rows(65, n)), (Some(n), 65 * n));
        }
        // a record without a shape draws square cells rather than none
        assert_eq!(FaceGlass::default().rows(48, 3), 144);
    }

    /// A saved picture's cells are whole pixels high: at the shown scale, else the next one up, else the largest.
    #[test]
    fn a_saved_picture_has_whole_cells() {
        let saved: Vec<u32> = (0..=9).map(|n| GLASS.saved_scale(n, 8)).collect();
        assert_eq!(saved, [3, 3, 3, 3, 6, 6, 6, 7, 7, 7]);
        let shaped = |pitch| FaceGlass { pitch, ..GLASS };
        assert!(
            (1..=8).all(|n| shaped([300, 300]).saved_scale(n, 8) == n),
            "square cells"
        );
        assert_eq!(shaped([100, 155]).saved_scale(2, 3), 2, "no scale to 3 has whole cells");
    }

    /// Unlit and at full light the ground is its recorded colour; between them it rises with the light, channel by
    /// channel, and a light above full is full.
    #[test]
    fn the_light_adds_to_the_room_s() {
        assert_eq!(GLASS.ground_at(0), GLASS.ground);
        assert_eq!(GLASS.ground_at(100), GLASS.ground_lit);
        assert_eq!(GLASS.ground_at(200), GLASS.ground_lit);
        for light in 0..100 {
            let (a, b) = (GLASS.ground_at(light), GLASS.ground_at(light + 1));
            assert!(a.iter().zip(&b).all(|(a, b)| a <= b), "{light}: {a:?} {b:?}");
        }
        // half the light is more than half the way for the eye: it is mixed as light, not as numbers
        assert!(GLASS.ground_at(50)[2] > 203, "{:?}", GLASS.ground_at(50));
    }

    /// Every sRGB value survives the way to light and back.
    #[test]
    fn a_colour_comes_back_from_its_light() {
        for v in 0..=u8::MAX {
            assert_eq!(encoded(linear(v)), v);
        }
    }
}
