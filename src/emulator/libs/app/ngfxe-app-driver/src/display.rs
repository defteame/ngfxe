// SPDX-License-Identifier: MPL-2.0

//! The LCD as the page's canvas shows it, drawn pixel-exact by the core: the LCD's RGB888 as RGBA, each LCD pixel a
//! `scale × scale` block (an integer, since the page shows the canvas at an integer number of device pixels per canvas
//! pixel with `image-rendering: pixelated`, so no pixel is blended), dimmed as the display's light leaves it
//! (`ngfxe_app_proto::status::dim_factor`: 40 % unlit to 100 % at full light; each channel `v × f / 100`, integer).
//! Screenshots are the session's and never dimmed.
//!
//! [`Screen`] keeps the last frame and redraws when the picture, its dimming or the scale changed, so a light that goes
//! out without a new frame dims the canvas too.

use ngfxe_app_proto::status::dim_factor;

/// The most canvas pixels per LCD pixel (the options' largest scale).
pub const MAX_SCALE: u32 = ngfxe_app_model::options::MAX_SCALE;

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

/// What the canvas shows and whether it must be drawn again.
#[derive(Clone, Debug)]
pub struct Screen {
    w: u16,
    h: u16,
    rgb: Vec<u8>,
    generation: Option<u64>,
    scale: u32,
    dim: bool,
    powered: bool,
    light: u8,
    /// What was drawn last: the frame's generation, the dimming, the scale.
    drawn: Option<(Option<u64>, u32, u32)>,
    picture: Picture,
}

impl Screen {
    /// A screen drawn at `scale`, dimmed or not.
    #[must_use]
    pub fn new(scale: u32, dim: bool) -> Screen {
        Screen {
            w: 0,
            h: 0,
            rgb: Vec::new(),
            generation: None,
            scale: scale.clamp(1, MAX_SCALE),
            dim,
            powered: false,
            light: 0,
            drawn: None,
            picture: Picture::default(),
        }
    }

    /// The scale and the dimming changed.
    pub fn set(&mut self, scale: u32, dim: bool) {
        self.scale = scale.clamp(1, MAX_SCALE);
        self.dim = dim;
    }

    /// The canvas pixels per LCD pixel.
    #[must_use]
    pub fn scale(&self) -> u32 {
        self.scale
    }

    /// A frame of the LCD (`w × h`, RGB888).
    pub fn frame(&mut self, w: u16, h: u16, generation: u64, rgb: &[u8]) {
        self.w = w;
        self.h = h;
        self.generation = Some(generation);
        self.rgb.clear();
        self.rgb.extend_from_slice(rgb);
    }

    /// A blank screen of `w × h` (a phone opening, or closed): black.
    pub fn blank(&mut self, w: u16, h: u16) {
        self.w = w;
        self.h = h;
        self.generation = None;
        self.rgb.clear();
        self.rgb.resize(usize::from(w) * usize::from(h) * 3, 0);
        self.drawn = None;
    }

    /// The display's light, from the phone's status.
    pub fn light(&mut self, powered: bool, display_light: u8) {
        self.powered = powered;
        self.light = display_light;
    }

    /// The dimming now, percent.
    #[must_use]
    pub fn dim_pct(&self) -> u32 {
        if self.dim {
            dim_factor(self.powered, self.light)
        } else {
            100
        }
    }

    /// The canvas's size: the LCD's times the scale.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (u32::from(self.w) * self.scale, u32::from(self.h) * self.scale)
    }

    /// The picture to draw when anything it shows changed since the last one drawn; `None` when nothing did.
    pub fn draw(&mut self) -> Option<&Picture> {
        let now = (self.generation, self.dim_pct(), self.scale);
        if self.w == 0 || self.h == 0 || self.drawn == Some(now) {
            return None;
        }
        let ok = render(&self.rgb, self.w, self.h, self.scale, now.1, &mut self.picture);
        if !ok {
            return None;
        }
        self.drawn = Some(now);
        Some(&self.picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut s = Screen::new(2, true);
        assert!(s.draw().is_none(), "no frame yet");
        s.frame(1, 1, 7, &[200, 100, 50]);
        s.light(true, 100);
        assert_eq!(s.draw().map(|p| p.rgba[..4].to_vec()), Some(vec![200, 100, 50, 255]));
        assert!(s.draw().is_none(), "nothing changed");
        s.light(true, 0);
        assert_eq!(s.dim_pct(), 40);
        assert_eq!(s.draw().map(|p| p.rgba[..4].to_vec()), Some(vec![80, 40, 20, 255]));
        s.set(3, false);
        assert_eq!(s.size(), (3, 3));
        assert_eq!(s.draw().map(|p| (p.width, p.rgba[0])), Some((3, 200)));
        s.blank(2, 2);
        assert_eq!(
            s.draw().map(|p| p.rgba.iter().filter(|&&b| b == 0).count()),
            Some(2 * 2 * 9 * 3)
        );
    }
}
