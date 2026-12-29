// SPDX-License-Identifier: MPL-2.0

//! The LCD as the page's canvas shows it, drawn pixel-exact by the core: the LCD's RGB888 as RGBA, each LCD pixel a
//! `scale × scale` block (an integer, since the page shows the canvas at an integer number of device pixels per canvas
//! pixel with `image-rendering: pixelated`, so no pixel is blended), dimmed as the display's light leaves it
//! (`ngfxe_app_proto::status::dim_factor`: 40 % unlit to 100 % at full light; each channel `v × f / 100`, integer).
//! Screenshots are the session's and never dimmed.
//!
//! A monochrome display is drawn by its glass instead ([`glass`]): its cells' shape, its colours by its light, the
//! glass round the cells as far as the page asks ([`Drawing::margin`]), and what shows in it from near, as strongly as
//! the page asks ([`Drawing::strength`]), unless it asks for it flat ([`Drawing::plain`]).
//!
//! [`Screen`] keeps the last frame and redraws when the picture, its light or the scale changed, so a light that goes
//! out without a new frame dims the canvas too.

use ngfxe_app_model::options::{LCD_STRENGTH, LCD_STRENGTH_MAX, LCD_STRENGTH_MIN};
use ngfxe_app_proto::face::Face;
use ngfxe_app_proto::status::dim_factor;

pub mod glass;

use glass::Painter;

/// The most canvas pixels per LCD pixel (the options' largest scale).
pub const MAX_SCALE: u32 = ngfxe_app_model::options::MAX_SCALE;

/// The most glass round the cells, canvas pixels a side: more than any page shows.
pub const MAX_MARGIN: u32 = 256;

/// How the page has the screen drawn (the protocol's `display`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawing {
    /// Canvas pixels per LCD pixel, 1 to [`MAX_SCALE`].
    pub scale: u32,
    /// Dimmed as the display's light leaves it.
    pub dim: bool,
    /// Canvas pixels of a monochrome display's glass round its cells, on every side; a colour display has none.
    pub margin: u32,
    /// A monochrome display's cells drawn flat, without the lines between them, their shadow and the glass's grain.
    pub plain: bool,
    /// How strongly those are drawn where it isn't, percent of the display part's own values: [`LCD_STRENGTH_MIN`] to
    /// [`LCD_STRENGTH_MAX`].
    pub strength: u32,
}

impl Drawing {
    /// What the page's `display` command asks for: no margin, and a glass as it looks from near by the display part's
    /// own values, unless it says.
    #[must_use]
    pub fn asked(scale: u32, dim: bool, margin: Option<u32>, plain: Option<bool>, strength: Option<u32>) -> Drawing {
        Drawing {
            scale,
            dim,
            margin: margin.unwrap_or_default(),
            plain: plain.unwrap_or_default(),
            strength: strength.unwrap_or(LCD_STRENGTH),
        }
    }

    /// The same within what a screen draws.
    fn held(self) -> Drawing {
        Drawing {
            scale: self.scale.clamp(1, MAX_SCALE),
            margin: self.margin.min(MAX_MARGIN),
            strength: self.strength.clamp(LCD_STRENGTH_MIN, LCD_STRENGTH_MAX),
            ..self
        }
    }
}

/// A picture as the canvas holds it: RGBA, row-major.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    /// Pixels across.
    pub width: u32,
    /// Pixels down.
    pub height: u32,
    /// `width × height × 4` bytes.
    pub rgba: Vec<u8>,
}

/// `rgb` (`w × h × 3`, row-major) into `out`: RGBA, `scale` (1 to [`MAX_SCALE`]) times larger each way, each channel
/// dimmed to `dim_pct` percent (100 leaves it). False when `rgb` is not `w × h × 3` bytes long (`out` then untouched).
pub fn render(rgb: &[u8], w: u16, h: u16, scale: u32, dim_pct: u32, out: &mut Picture) -> bool {
    let (w, h) = (usize::from(w), usize::from(h));
    if rgb.len() != w * h * 3 {
        return false;
    }
    let s = scale.clamp(1, MAX_SCALE) as usize;
    let row = w * s * 4;
    out.width = (w * s) as u32;
    out.height = (h * s) as u32;
    out.rgba.clear();
    out.rgba.resize(row * h * s, 0);
    let dim = |v: u8| -> u8 {
        if dim_pct >= 100 {
            v
        } else {
            u8::try_from(u32::from(v) * dim_pct / 100).unwrap_or(u8::MAX)
        }
    };
    for y in 0..h {
        let line = &mut out.rgba[y * s * row..(y * s + 1) * row];
        for x in 0..w {
            let p = &rgb[(y * w + x) * 3..(y * w + x) * 3 + 3];
            let px = [dim(p[0]), dim(p[1]), dim(p[2]), 0xFF];
            for k in 0..s {
                line[(x * s + k) * 4..(x * s + k) * 4 + 4].copy_from_slice(&px);
            }
        }
        // the block's other rows copy its first
        let (first, rest) = out.rgba[y * s * row..(y + 1) * s * row].split_at_mut(row);
        for r in rest.chunks_exact_mut(row) {
            r.copy_from_slice(first);
        }
    }
    true
}

/// What a [`Screen`] drew last: the frame's generation, its light (a colour display's dimming, percent; a glass's light,
/// `None` while it is empty), the picture's scale, its margin and how strongly what shows in a glass from near was drawn
/// (`None`: flat).
type Drawn = (Option<u64>, Option<u32>, u32, u32, Option<u32>);

/// What the canvas shows and whether it must be drawn again.
#[derive(Clone, Debug)]
pub struct Screen {
    w: u16,
    h: u16,
    rgb: Vec<u8>,
    generation: Option<u64>,
    how: Drawing,
    /// The page enlarges a colour display's picture itself (the desktop's): it is drawn at 1 × here.
    enlarged_after: bool,
    powered: bool,
    light: u8,
    /// A monochrome display's glass.
    glass: Option<Painter>,
    /// The phone has shown a dark cell since it was switched on: its glass shows the field of cells.
    driven: bool,
    drawn: Option<Drawn>,
    picture: Picture,
}

impl Screen {
    /// A screen drawn as the page asks.
    #[must_use]
    pub fn new(how: Drawing) -> Screen {
        Screen {
            w: 0,
            h: 0,
            rgb: Vec::new(),
            generation: None,
            how: how.held(),
            enlarged_after: false,
            powered: false,
            light: 0,
            glass: None,
            driven: false,
            drawn: None,
            picture: Picture::default(),
        }
    }

    /// A screen whose colour pictures the page enlarges to the scale itself: drawn at 1 × here, 64 KB a frame in place
    /// of megabytes. A glass is drawn at the scale all the same: its cells are no square blocks
    /// ([`Screen::drawn_whole`]).
    #[must_use]
    pub fn enlarged_after(how: Drawing) -> Screen {
        Screen {
            enlarged_after: true,
            ..Screen::new(how)
        }
    }

    /// The page asks for it drawn another way.
    pub fn set(&mut self, how: Drawing) {
        self.how = how.held();
    }

    /// The canvas pixels per LCD pixel.
    #[must_use]
    pub fn scale(&self) -> u32 {
        self.how.scale
    }

    /// A frame of the LCD (`w × h`, RGB888).
    pub fn frame(&mut self, w: u16, h: u16, generation: u64, rgb: &[u8]) {
        self.w = w;
        self.h = h;
        self.generation = Some(generation);
        self.rgb.clear();
        self.rgb.extend_from_slice(rgb);
    }

    /// A phone of this face opening: the screen of its display `n` (0 the main one) blank, a monochrome one drawn by its
    /// glass from now on. A phone without such a display shows nothing on it.
    pub fn opening(&mut self, face: &Face, n: u8) {
        let own = face.displays.get(usize::from(n));
        let (w, h) = match own {
            _ if n == 0 => (face.lcd_w, face.lcd_h),
            Some(d) => (d.w, d.h),
            None => (0, 0),
        };
        self.glass = own.and_then(|d| d.glass).map(Painter::new);
        self.blank(w, h);
    }

    /// A blank screen of `w × h` (a phone opening, or closed): black, or the empty glass.
    pub fn blank(&mut self, w: u16, h: u16) {
        self.w = w;
        self.h = h;
        self.generation = None;
        self.rgb.clear();
        self.rgb.resize(usize::from(w) * usize::from(h) * 3, 0);
        self.drawn = None;
    }

    /// Whether it has got no picture of the phone it is blank for.
    #[must_use]
    pub fn waits(&self) -> bool {
        self.generation.is_none() && self.w > 0
    }

    /// The display's light, from the phone's status.
    pub fn light(&mut self, powered: bool, display_light: u8) {
        self.powered = powered;
        self.light = display_light;
    }

    /// The dimming now, percent.
    #[must_use]
    pub fn dim_pct(&self) -> u32 {
        if self.how.dim {
            dim_factor(self.powered, self.light)
        } else {
            100
        }
    }

    /// The light a glass is drawn by, percent; `None` with the phone off or before its first picture: the empty glass.
    fn glass_light(&self) -> Option<u8> {
        let shows = self.powered && self.generation.is_some();
        shows.then(|| if self.how.dim { self.light.min(100) } else { 100 })
    }

    /// Whether the picture is drawn at the canvas's size, not at 1 × for the page to enlarge.
    #[must_use]
    pub fn drawn_whole(&self) -> bool {
        self.glass.is_some() || !self.enlarged_after
    }

    /// The canvas's size: the LCD's times the scale; a glass's as high as its cells are, with its margin.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        let Drawing { scale, margin, .. } = self.how;
        let wide = u32::from(self.w) * scale;
        match &self.glass {
            Some(g) => (wide + 2 * margin, g.glass().rows(self.h, scale) + 2 * margin),
            None => (wide, u32::from(self.h) * scale),
        }
    }

    /// The picture to draw when anything it shows changed since the last one drawn; `None` when nothing did.
    pub fn draw(&mut self) -> Option<&Picture> {
        let scale = if self.drawn_whole() { self.how.scale } else { 1 };
        let (dim, light) = (self.dim_pct(), self.glass_light());
        let (shown, margin, near) = if self.glass.is_some() {
            let near = (!self.how.plain).then_some(self.how.strength);
            (light.map(u32::from), self.how.margin, near)
        } else {
            (Some(dim), 0, None)
        };
        let now = (self.generation, shown, scale, margin, near);
        if self.w == 0 || self.h == 0 || self.drawn == Some(now) {
            return None;
        }
        // a phone that starts leaves its display blank a while: the glass alone, until the first picture; cleared
        // between two pictures later, the field of cells stays
        self.driven = light.is_some() && (self.driven || self.rgb.iter().any(|&v| v < u8::MAX));
        let ok = match &mut self.glass {
            Some(glass) => {
                let cells = self.driven.then_some(self.rgb.as_slice());
                let size = [self.w, self.h];
                let paint = if let Some(strength) = near {
                    glass.strength(strength);
                    Painter::paint_detailed
                } else {
                    Painter::paint
                };
                paint(glass, cells, size, scale, margin, light.unwrap_or(0), &mut self.picture)
            }
            None => render(&self.rgb, self.w, self.h, scale, dim, &mut self.picture),
        };
        if !ok {
            return None;
        }
        self.drawn = Some(now);
        Some(&self.picture)
    }
}

/// A screenshot's pixels (`rgb`, `w × h`, the session's) as a monochrome display shows them fully lit, its cells alone
/// and flat: RGB, `scale` pixels a cell across, and the picture's size; `None` on a colour display, whose screenshot is
/// those pixels enlarged.
#[must_use]
pub fn lit(face: &Face, rgb: &[u8], w: u16, h: u16, scale: u32) -> Option<(Vec<u8>, u32, u32)> {
    let mut p = Picture::default();
    if !Painter::new(*face.glass()?).paint(Some(rgb), [w, h], scale, 0, 100, &mut p) {
        return None;
    }
    let rgb = p.rgba.chunks_exact(4).flat_map(|px| [px[0], px[1], px[2]]).collect();
    Some((rgb, p.width, p.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drawn at `scale` with no glass round the cells, a monochrome display flat.
    fn at(scale: u32, dim: bool) -> Drawing {
        Drawing {
            scale,
            dim,
            margin: 0,
            plain: true,
            strength: LCD_STRENGTH,
        }
    }

    #[test]
    fn pixels_are_blocks_and_dim_as_c_dims() {
        // 2 × 1: a white pixel and a mid-grey one
        let rgb = [255, 255, 255, 101, 102, 103];
        let mut p = Picture::default();
        assert!(render(&rgb, 2, 1, 3, 100, &mut p));
        assert_eq!((p.width, p.height), (6, 3));
        assert_eq!(p.rgba.len(), 6 * 3 * 4);
        for y in 0..3 {
            for x in 0..6 {
                let at = (y * 6 + x) * 4;
                let want: [u8; 4] = if x < 3 {
                    [255, 255, 255, 255]
                } else {
                    [101, 102, 103, 255]
                };
                assert_eq!(p.rgba[at..at + 4], want, "({x}, {y})");
            }
        }
        // unlit: 40 %, v * 40 / 100 truncated
        assert!(render(&rgb, 2, 1, 1, 40, &mut p));
        assert_eq!(p.rgba, [102, 102, 102, 255, 40, 40, 41, 255]);
        assert!(!render(&rgb[..5], 2, 1, 1, 100, &mut p), "a short frame is refused");
        assert!(render(&rgb, 2, 1, 0, 100, &mut p) && p.width == 2, "scale 0 draws at 1");
        assert!(render(&rgb, 2, 1, 99, 100, &mut p) && p.width == 2 * MAX_SCALE);
    }

    #[test]
    fn a_screen_draws_when_its_picture_or_its_light_changes() {
        let mut s = Screen::new(at(2, true));
        assert!(s.draw().is_none(), "no frame yet");
        s.frame(1, 1, 7, &[200, 100, 50]);
        s.light(true, 100);
        assert_eq!(s.draw().map(|p| p.rgba[..4].to_vec()), Some(vec![200, 100, 50, 255]));
        assert!(s.draw().is_none(), "nothing changed");
        s.light(true, 0);
        assert_eq!(s.dim_pct(), 40);
        assert_eq!(s.draw().map(|p| p.rgba[..4].to_vec()), Some(vec![80, 40, 20, 255]));
        s.set(Drawing {
            margin: 9,
            ..at(3, false)
        });
        assert_eq!(s.size(), (3, 3), "a colour display has no glass round it");
        assert_eq!(s.draw().map(|p| (p.width, p.rgba[0])), Some((3, 200)));
        s.blank(2, 2);
        assert_eq!(
            s.draw().map(|p| p.rgba.iter().filter(|&&b| b == 0).count()),
            Some(2 * 2 * 9 * 3)
        );
    }

    /// A face of 4 × 2 cells, 0.32 × 0.42 mm each.
    fn mono() -> Face {
        use ngfxe_app_proto::face::{FaceDisplay, FaceGlass, GlassDetail};
        Face {
            lcd_w: 4,
            lcd_h: 2,
            displays: vec![FaceDisplay {
                id: "main".into(),
                w: 4,
                h: 2,
                touch: false,
                commands: None,
                glass: Some(FaceGlass {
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
                }),
            }],
            ..Face::default()
        }
    }

    /// A picture's first pixel and the one a cell to its right, and its size.
    type Seen = ([u8; 3], [u8; 3], (u32, u32));

    /// What a screen draws now.
    fn seen(s: &mut Screen) -> Option<Seen> {
        let n = s.scale() as usize;
        s.draw().map(|p| {
            let px = |x: usize| [p.rgba[x * 4], p.rgba[x * 4 + 1], p.rgba[x * 4 + 2]];
            (px(0), px(n), (p.width, p.height))
        })
    }

    /// A monochrome phone's screen: the empty glass until it shows something and while it is off, its picture in the
    /// glass's colours by its light, drawn again for each step of the light and for nothing else.
    #[test]
    fn a_glass_shows_its_light_and_is_empty_when_off() {
        let face = mono();
        let g = *face.glass().expect("a glass");
        // a clear cell, then a dark one
        let rgb: Vec<u8> = (0..8).flat_map(|i| [if i % 2 == 0 { 255 } else { 0 }; 3]).collect();
        for mut s in [Screen::new(at(3, true)), Screen::enlarged_after(at(3, true))] {
            s.opening(&face, 0);
            let size = (12, 8);
            assert!(s.drawn_whole());
            assert_eq!((s.size(), seen(&mut s)), (size, Some((g.ground, g.ground, size))));
            s.frame(4, 2, 1, &rgb);
            assert_eq!(
                seen(&mut s),
                Some((g.ground, g.ground, size)),
                "off: the glass is empty"
            );
            s.light(true, 0);
            assert_eq!(seen(&mut s), Some((g.ground, g.ink, size)), "unlit: no dimming");
            s.light(true, 100);
            assert_eq!(seen(&mut s), Some((g.ground_lit, g.ink_lit, size)));
            assert_eq!(seen(&mut s), None, "nothing changed");
            s.light(true, 99);
            assert!(seen(&mut s).is_some(), "each step of the light is drawn");
            s.set(at(2, false));
            let size = (8, 5);
            assert_eq!((s.size(), seen(&mut s)), (size, Some((g.ground_lit, g.ink_lit, size))));
            // the glass round the cells, as the page asks
            s.set(Drawing {
                margin: 3,
                ..at(2, false)
            });
            let size = (8 + 6, 5 + 6);
            assert_eq!(
                (s.size(), seen(&mut s)),
                (size, Some((g.ground_lit, g.ground_lit, size)))
            );
            assert_eq!(seen(&mut s), None, "nothing changed");
            // another phone, a colour one
            let colour = Face {
                lcd_w: 2,
                lcd_h: 1,
                ..Face::default()
            };
            s.opening(&colour, 0);
            assert!(
                s.draw()
                    .is_some_and(|p| p.rgba.chunks_exact(4).all(|px| px == [0, 0, 0, 255]))
            );
        }
    }

    /// A canvas given while its phone opens waits for a picture, whatever it is drawn as meanwhile; one of a display
    /// the phone does not have waits for none.
    #[test]
    fn a_screen_waits_until_its_first_picture() {
        let mut face = mono();
        let mut s = Screen::new(at(1, false));
        assert!(!s.waits(), "no phone");
        s.opening(&face, 0);
        assert!(s.waits() && s.draw().is_some() && s.waits(), "blank");
        s.frame(
            face.lcd_w,
            face.lcd_h,
            7,
            &vec![0; usize::from(face.lcd_w) * usize::from(face.lcd_h) * 3],
        );
        assert!(!s.waits());
        face.displays.truncate(1);
        s.opening(&face, 1);
        assert!(!s.waits(), "the phone has one display");
    }

    /// Each of a phone's displays has a screen of its own size, blank while the phone opens; one the phone lacks draws
    /// nothing.
    #[test]
    fn a_screen_is_of_one_display() {
        use ngfxe_app_proto::face::FaceDisplay;
        let display = |id: &str, w, h| FaceDisplay {
            id: id.into(),
            w,
            h,
            touch: false,
            commands: None,
            glass: None,
        };
        let face = Face {
            lcd_w: 8,
            lcd_h: 2,
            displays: vec![display("main", 8, 2), display("cover", 3, 3)],
            ..Face::default()
        };
        for (n, size) in [(0, (16, 4)), (1, (6, 6)), (2, (0, 0))] {
            let mut s = Screen::new(at(2, true));
            s.opening(&face, n);
            assert_eq!(s.size(), size, "display {n}");
            assert_eq!(s.draw().map(|p| (p.width, p.height)), (n < 2).then_some(size));
        }
    }

    /// The page's command as it comes: what it leaves out is no margin, and the look from near by the display's own
    /// values.
    #[test]
    fn the_page_asks_for_a_drawing() {
        use ngfxe_app_proto::protocol::{Command, envelope};
        let asked =
            |rest: &str| match envelope::command_of(&format!(r#"{{"type":"display","scale":3,"dim":true{rest}}}"#)) {
                Ok(Command::Display {
                    display: None,
                    scale,
                    dim,
                    margin,
                    plain,
                    strength,
                }) => Drawing::asked(scale, dim, margin, plain, strength),
                other => panic!("{rest}: {other:?}"),
            };
        let near = Drawing {
            plain: false,
            ..at(3, true)
        };
        assert_eq!(asked(""), near);
        assert_eq!(asked(r#","margin":9,"plain":false"#), Drawing { margin: 9, ..near });
        assert_eq!(asked(r#","plain":true"#), at(3, true));
        assert_eq!(asked(r#","strength":150"#), Drawing { strength: 150, ..near });
    }

    /// A glass is drawn again at once as the page asks for it stronger or weaker, within the range; what isn't there
    /// isn't drawn again: a flat glass, a colour display.
    #[test]
    fn a_glass_is_as_strong_as_the_page_asks() {
        let face = mono();
        let rgb: Vec<u8> = (0..8).flat_map(|i| [if i % 2 == 0 { 255 } else { 0 }; 3]).collect();
        let how = |plain: bool, strength: u32| Drawing {
            plain,
            strength,
            ..at(4, true)
        };
        let mut s = Screen::new(how(false, LCD_STRENGTH));
        s.opening(&face, 0);
        s.frame(4, 2, 1, &rgb);
        s.light(true, 100);
        let own = s.draw().cloned().expect("drawn");
        let mut seen = vec![own.clone()];
        for strength in [LCD_STRENGTH_MIN, LCD_STRENGTH_MAX] {
            s.set(how(false, strength));
            let p = s.draw().cloned().expect("drawn again");
            assert!(!seen.contains(&p), "{strength} %: a picture of its own");
            assert!(s.draw().is_none(), "nothing changed");
            // past the range, the end nearest
            let far = if strength < LCD_STRENGTH { 0 } else { 1000 };
            s.set(how(false, far));
            assert_eq!(s.draw(), None, "{far} %: the range's end, as it is");
            seen.push(p);
        }
        s.set(how(false, LCD_STRENGTH));
        assert_eq!(s.draw(), Some(&own), "and as it was");
        s.set(how(true, LCD_STRENGTH));
        assert!(s.draw().is_some());
        s.set(how(true, LCD_STRENGTH_MIN));
        assert!(s.draw().is_none(), "flat, there is nothing to make weaker");

        let mut s = Screen::new(how(false, LCD_STRENGTH));
        s.frame(4, 2, 1, &rgb);
        s.light(true, 50);
        assert!(s.draw().is_some());
        s.set(how(false, LCD_STRENGTH_MIN));
        assert!(s.draw().is_none(), "a colour display has no glass");
    }

    /// A glass is drawn with what shows in it from near or flat, as the page asks: again at once when that changes, and
    /// flat exactly as it was. A colour display's picture is the same either way and isn't drawn again for it.
    #[test]
    fn a_glass_is_flat_when_the_page_asks() {
        let near = |plain: bool| Drawing { plain, ..at(4, true) };
        let face = mono();
        let rgb: Vec<u8> = (0..8).flat_map(|i| [if i % 2 == 0 { 255 } else { 0 }; 3]).collect();
        let mut s = Screen::new(near(true));
        s.opening(&face, 0);
        s.frame(4, 2, 1, &rgb);
        s.light(true, 100);
        let flat = s.draw().cloned().expect("drawn");
        assert_eq!(flat.rgba[..4], flat.rgba[4..8], "one colour a cell");
        s.set(near(false));
        let detailed = s.draw().cloned().expect("drawn again");
        assert_eq!((detailed.width, detailed.height), (flat.width, flat.height));
        assert_ne!(detailed, flat);
        assert!(s.draw().is_none(), "nothing changed");
        s.set(near(true));
        assert_eq!(s.draw(), Some(&flat));
        // a screenshot is flat whatever the page asks
        let (shot, ..) = lit(&face, &rgb, 4, 2, 4).expect("a glass");
        let drawn: Vec<u8> = flat.rgba.chunks_exact(4).flat_map(|px| px[..3].to_vec()).collect();
        assert_eq!(shot, drawn);

        let mut s = Screen::new(near(true));
        s.frame(4, 2, 1, &rgb);
        s.light(true, 50);
        assert!(s.draw().is_some());
        s.set(near(false));
        assert!(s.draw().is_none(), "a colour display has no glass");
    }

    /// The field of cells shows in the glass from the phone's first picture until it is off: not in the blank display of
    /// a phone that starts, and still when the phone clears it later. Flat, a blank display is the glass alone.
    #[test]
    fn a_glass_shows_its_cells_from_the_first_picture_on() {
        const BLANK: [u8; 24] = [u8::MAX; 24];
        let face = mono();
        let mut one_dark = BLANK;
        one_dark[..3].fill(0);
        for plain in [false, true] {
            let how = Drawing {
                margin: 8,
                plain,
                ..at(4, true)
            };
            let painted = |cells: Option<&[u8]>, light: u8| {
                let mut p = Picture::default();
                let mut glass = Painter::new(*face.glass().expect("a monochrome display"));
                let paint = if plain { Painter::paint } else { Painter::paint_detailed };
                assert!(paint(&mut glass, cells, [4, 2], 4, 8, light, &mut p));
                p
            };
            assert_eq!(painted(Some(&BLANK), 100) == painted(None, 100), plain);
            let mut s = Screen::new(how);
            s.opening(&face, 0);
            assert_eq!(s.draw(), Some(&painted(None, 0)));
            for start in 0..2 {
                s.light(true, 100);
                s.frame(4, 2, 4 * start + 1, &BLANK);
                assert_eq!(s.draw(), Some(&painted(None, 100)), "nothing shown yet");
                s.frame(4, 2, 4 * start + 2, &one_dark);
                assert_eq!(s.draw(), Some(&painted(Some(&one_dark), 100)));
                s.frame(4, 2, 4 * start + 3, &BLANK);
                assert_eq!(s.draw(), Some(&painted(Some(&BLANK), 100)), "cleared");
                s.light(false, 0);
                assert_eq!(s.draw(), Some(&painted(None, 0)), "off");
            }
        }
    }

    /// Where the page enlarges the picture, a colour display's is drawn at 1 ×, its canvas told at the scale.
    #[test]
    fn a_page_that_enlarges_gets_a_colour_picture_at_one_to_one() {
        let mut s = Screen::enlarged_after(at(4, true));
        s.frame(2, 1, 1, &[255, 255, 255, 101, 102, 103]);
        s.light(true, 0);
        assert!(!s.drawn_whole());
        assert_eq!(s.size(), (8, 4));
        assert_eq!(
            s.draw().map(|p| (p.width, p.height, p.rgba.clone())),
            Some((2, 1, vec![102, 102, 102, 255, 40, 40, 41, 255]))
        );
        s.set(at(5, true));
        assert!(s.draw().is_none(), "the page enlarges what it has");
    }

    /// A screenshot of a monochrome display is the glass fully lit; of a colour one, the session's pixels.
    #[test]
    fn a_screenshot_shows_the_glass_fully_lit() {
        let face = mono();
        let g = *face.glass().expect("a glass");
        let rgb: Vec<u8> = (0..8).flat_map(|i| [if i % 2 == 0 { 255 } else { 0 }; 3]).collect();
        let (shot, w, h) = lit(&face, &rgb, 4, 2, 3).expect("a glass");
        assert_eq!((w, h, shot.len()), (12, 8, 12 * 8 * 3));
        assert_eq!((&shot[..3], &shot[9..12]), (&g.ground_lit[..], &g.ink_lit[..]));
        assert_eq!(lit(&Face::default(), &rgb, 4, 2, 3), None);
    }
}
