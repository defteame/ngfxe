// SPDX-License-Identifier: MPL-2.0

//! Pictures for a 128-pixel screen. A picture passes unchanged when the phone shows its format and it fits the size
//! and octet caps. Otherwise it is decoded (GIF's first frame, PNG, JPEG, WBMP), scaled down (an alpha-weighted area
//! average) and encoded in the first format the phone shows, JPEG first for a JPEG and GIF first otherwise (GIF and
//! PNG in up to 256 of the screens' 4,096 colours, by median cut). Lower qualities or fewer colours, then smaller
//! sizes, are tried until it fits the octet cap. All arithmetic is integer: the same octets in give the same octets
//! out, natively and in wasm.
//!
//! For a one-bit screen ([`Policy::two_tone`]) every picture of more than black and white becomes a WBMP. The phone
//! draws its colours as they are nearest to black or white, so a photograph would come out as a black box. The picture is
//! scaled first and made black and white after that: a photograph is dithered, and a logo or a drawing is cut at one tone
//! so that it keeps clean edges and whole lines (`two_tone`).

pub mod gif;
pub mod jpeg;
pub mod png;
mod two_tone;
pub mod wbmp;

use alloc::vec;
use alloc::vec::Vec;

pub use ngfxe_media_image::{Error, Image};

use two_tone::Drawing;

/// The most pixels the gateway decodes \[S\], about a 4-megapixel photograph; a larger picture is refused.
pub const MAX_PX: u32 = 4 << 20;

/// A picture format.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Format {
    /// GIF.
    Gif,
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// WBMP.
    Wbmp,
}

impl Format {
    /// Its media type.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Format::Gif => "image/gif",
            Format::Png => "image/png",
            Format::Jpeg => "image/jpeg",
            Format::Wbmp => "image/vnd.wap.wbmp",
        }
    }

    /// Whether `t` (lower case) is the media type of a format read here, `image/jpg` with it.
    pub(crate) fn is_read(t: &str) -> bool {
        t == "image/jpg"
            || [Format::Gif, Format::Png, Format::Jpeg, Format::Wbmp]
                .iter()
                .any(|f| f.content_type() == t)
    }

    const fn bit(self) -> u8 {
        match self {
            Format::Gif => 1,
            Format::Png => 2,
            Format::Jpeg => 4,
            Format::Wbmp => 8,
        }
    }
}

/// A set of formats.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Formats(pub u8);

impl Formats {
    /// Every format.
    pub const ALL: Formats = Formats(15);

    /// The set with `f` added.
    #[must_use]
    pub const fn with(self, f: Format) -> Formats {
        Formats(self.0 | f.bit())
    }

    /// Whether it holds `f`.
    #[must_use]
    pub const fn has(self, f: Format) -> bool {
        self.0 & f.bit() != 0
    }
}

/// The format of `b` and its size, from its header alone.
#[must_use]
pub fn sniff(b: &[u8]) -> Option<(Format, u32, u32)> {
    if let Some((w, h)) = gif::size(b) {
        return Some((Format::Gif, w, h));
    }
    if let Some((w, h)) = png::size(b) {
        return Some((Format::Png, w, h));
    }
    if let Some((w, h)) = jpeg::size(b) {
        return Some((Format::Jpeg, w, h));
    }
    if let Some((w, h)) = wbmp::size(b) {
        return Some((Format::Wbmp, w, h));
    }
    None
}

/// `b` decoded.
///
/// # Errors
///
/// The format's decoder's error, or [`Error::Bad`] for a format not decoded here.
pub fn decode(b: &[u8]) -> Result<Image, Error> {
    match sniff(b).map(|s| s.0) {
        Some(Format::Gif) => gif::decode(b, MAX_PX),
        Some(Format::Png) => png::decode(b, MAX_PX),
        Some(Format::Jpeg) => jpeg::decode(b, MAX_PX),
        Some(Format::Wbmp) => wbmp::decode(b, MAX_PX),
        None => Err(Error::Bad("not a picture")),
    }
}

/// `img` scaled to `w` × `h` (at most its own size): each pixel the alpha-weighted mean of the source area it covers.
#[must_use]
pub fn scale(img: &Image, w: u32, h: u32) -> Image {
    let (w, h) = (w.clamp(1, img.w.max(1)), h.clamp(1, img.h.max(1)));
    if (w, h) == (img.w, img.h) {
        return img.clone();
    }
    let mut out = Image::new(w, h);
    for y in 0..h {
        let (y0, y1) = (y * img.h / h, ((y + 1) * img.h).div_ceil(h).max(y * img.h / h + 1));
        for x in 0..w {
            let (x0, x1) = (x * img.w / w, ((x + 1) * img.w).div_ceil(w).max(x * img.w / w + 1));
            let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1.min(img.h) {
                for sx in x0..x1.min(img.w) {
                    let p = img.px[(sy * img.w + sx) as usize];
                    let pa = u64::from(p[3]);
                    r += u64::from(p[0]) * pa;
                    g += u64::from(p[1]) * pa;
                    b += u64::from(p[2]) * pa;
                    a += pa;
                    n += 1;
                }
            }
            let d = a.max(1);
            out.px[(y * w + x) as usize] = if a == 0 {
                [0, 0, 0, 0]
            } else {
                [
                    ((r + d / 2) / d) as u8,
                    ((g + d / 2) / d) as u8,
                    ((b + d / 2) / d) as u8,
                    ((a + n / 2) / n.max(1)) as u8,
                ]
            };
        }
    }
    out
}

/// The nearest of the screens' 4,096 colours (4 bits a channel) \[D: the displays' 12-bit mode, `lcd colmod=0x03`\].
fn c12(p: [u8; 4]) -> u16 {
    let q = |c: u8| ((u32::from(c) * 15 + 127) / 255) as u16;
    q(p[0]) << 8 | q(p[1]) << 4 | q(p[2])
}

fn c24(c: u16) -> [u8; 3] {
    [
        ((c >> 8) & 15) as u8 * 17,
        ((c >> 4) & 15) as u8 * 17,
        (c & 15) as u8 * 17,
    ]
}

/// `img` in at most `max` (2…256) colours: the indices, the palette, and the transparent index (for pixels under half
/// opaque), if any. Colours are first reduced to the screens' 4,096; when more than `max` remain, median cut splits
/// the box of the most pixels at its weighted median along its longest channel until there are `max`, each box's
/// colour its weighted mean.
#[must_use]
pub fn quantize(img: &Image, max: usize) -> (Vec<u8>, Vec<[u8; 3]>, Option<u8>) {
    let max = max.clamp(2, 256);
    let mut hist = vec![0u32; 4096];
    let mut any_clear = false;
    for &p in &img.px {
        if p[3] < 128 {
            any_clear = true;
        } else {
            hist[usize::from(c12(p))] += 1;
        }
    }
    let slots = if any_clear { max - 1 } else { max };
    let used: Vec<u16> = (0..4096u16).filter(|&c| hist[usize::from(c)] > 0).collect();
    let mut map = vec![0u8; 4096];
    let mut palette: Vec<[u8; 3]> = Vec::new();
    if used.len() <= slots {
        for (k, &c) in used.iter().enumerate() {
            map[usize::from(c)] = k as u8;
            palette.push(c24(c));
        }
    } else {
        // boxes of colours, split until there are `slots`
        let mut boxes: Vec<Vec<u16>> = vec![used];
        while boxes.len() < slots {
            let weight = |b: &Vec<u16>| b.iter().map(|&c| u64::from(hist[usize::from(c)])).sum::<u64>();
            let Some(i) = (0..boxes.len())
                .filter(|&i| boxes[i].len() > 1)
                .max_by_key(|&i| (weight(&boxes[i]), core::cmp::Reverse(i)))
            else {
                break;
            };
            let b = core::mem::take(&mut boxes[i]);
            let ch = |c: u16, k: u32| (c >> (8 - 4 * k)) & 15;
            let range = |k: u32| {
                let (lo, hi) = b
                    .iter()
                    .fold((15, 0), |(lo, hi), &c| (lo.min(ch(c, k)), hi.max(ch(c, k))));
                hi - lo
            };
            let k = (0..3u32)
                .max_by_key(|&k| (range(k), core::cmp::Reverse(k)))
                .unwrap_or(0);
            let mut s = b;
            s.sort_by_key(|&c| (ch(c, k), c));
            let total = weight(&s);
            let mut acc = 0u64;
            let mut cut = 1usize;
            for (j, &c) in s.iter().enumerate() {
                acc += u64::from(hist[usize::from(c)]);
                if acc * 2 >= total {
                    cut = (j + 1).clamp(1, s.len() - 1);
                    break;
                }
            }
            let rest = s.split_off(cut);
            boxes[i] = s;
            boxes.push(rest);
        }
        for (k, b) in boxes.iter().enumerate() {
            let (mut r, mut g, mut bl, mut n) = (0u64, 0u64, 0u64, 0u64);
            for &c in b {
                let w = u64::from(hist[usize::from(c)]);
                let [cr, cg, cb] = c24(c);
                r += u64::from(cr) * w;
                g += u64::from(cg) * w;
                bl += u64::from(cb) * w;
                n += w;
                map[usize::from(c)] = k as u8;
            }
            let n = n.max(1);
            palette.push([
                ((r + n / 2) / n) as u8,
                ((g + n / 2) / n) as u8,
                ((bl + n / 2) / n) as u8,
            ]);
        }
    }
    let clear = any_clear.then_some(palette.len() as u8);
    if any_clear {
        palette.push([255, 255, 255]);
    }
    let idx = img
        .px
        .iter()
        .map(|&p| {
            if p[3] < 128 {
                clear.unwrap_or(0)
            } else {
                map[usize::from(c12(p))]
            }
        })
        .collect();
    (idx, palette, clear)
}

/// What the phone shows of pictures.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Policy {
    /// The formats it shows.
    pub formats: Formats,
    /// The widest picture it gets, in pixels.
    pub max_w: u32,
    /// The tallest picture it gets, in pixels.
    pub max_h: u32,
    /// The largest picture it gets, in octets.
    pub max_bytes: usize,
    /// Its screen has one bit a pixel.
    pub two_tone: bool,
}

/// A picture for the phone: its format and octets.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Out {
    /// Its format.
    pub format: Format,
    /// Its octets.
    pub bytes: Vec<u8>,
    /// Its width.
    pub w: u32,
    /// Its height.
    pub h: u32,
    /// Whether it passed unchanged.
    pub passed: bool,
}

/// The size `w` × `h` fitted into `max_w` × `max_h`, the aspect kept (at least 1 × 1).
#[must_use]
pub fn fit(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w <= max_w && h <= max_h {
        return (w.max(1), h.max(1));
    }
    let (w64, h64) = (u64::from(w.max(1)), u64::from(h.max(1)));
    // the smaller of the two scales, rounded to the nearest pixel
    if w64 * u64::from(max_h) >= h64 * u64::from(max_w) {
        (max_w, ((h64 * u64::from(max_w) + w64 / 2) / w64).max(1) as u32)
    } else {
        (((w64 * u64::from(max_h) + h64 / 2) / h64).max(1) as u32, max_h)
    }
}

fn encode_as(img: &Image, f: Format, step: u8) -> Vec<u8> {
    match f {
        Format::Jpeg => jpeg::encode(img, [75, 60, 45, 30][usize::from(step.min(3))]),
        Format::Gif | Format::Png => {
            let (idx, pal, t) = quantize(img, [256, 64, 16, 4][usize::from(step.min(3))]);
            if f == Format::Gif {
                gif::encode(img.w as u16, img.h as u16, &idx, &pal, t)
            } else {
                png::encode(img.w, img.h, &idx, &pal, t)
            }
        }
        Format::Wbmp => wbmp::encode(img),
    }
}

/// The picture `b` for a phone of `pol`: passed when it fits, else converted; `None` when it is not a picture read
/// here or cannot get under the cap.
#[must_use]
pub fn adapt(b: &[u8], pol: &Policy) -> Option<Out> {
    let (f, w, h) = sniff(b)?;
    let fits = pol.formats.has(f) && w <= pol.max_w && h <= pol.max_h && b.len() <= pol.max_bytes;
    let passed = || {
        Some(Out {
            format: f,
            bytes: b.to_vec(),
            w,
            h,
            passed: true,
        })
    };
    if fits && !pol.two_tone {
        return passed();
    }
    let img = match decode(b) {
        Ok(img) if fits && img.px.iter().all(two_tone::is_two_tone) => return passed(),
        Ok(img) => img,
        Err(_) if fits => return passed(),
        Err(_) => return None,
    };
    let order: &[Format] = if pol.two_tone {
        &[Format::Wbmp, Format::Gif, Format::Png, Format::Jpeg]
    } else if f == Format::Jpeg {
        &[Format::Jpeg, Format::Gif, Format::Png, Format::Wbmp]
    } else {
        &[Format::Gif, Format::Png, Format::Jpeg, Format::Wbmp]
    };
    let out = *order.iter().find(|&&o| pol.formats.has(o))?;
    let drawing = if pol.two_tone { Drawing::of(&img) } else { None };
    let (mut tw, mut th) = fit(img.w, img.h, pol.max_w, pol.max_h);
    for _ in 0..4 {
        let s = drawing
            .as_ref()
            .map_or_else(|| scale(&img, tw, th), |d| d.scale(tw, th));
        for step in 0..4u8 {
            let e = encode_as(&s, out, step);
            if e.len() <= pol.max_bytes {
                return Some(Out {
                    format: out,
                    bytes: e,
                    w: s.w,
                    h: s.h,
                    passed: false,
                });
            }
            if out == Format::Wbmp {
                break;
            }
        }
        tw = (tw / 2).max(1);
        th = (th / 2).max(1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.px[(y * w + x) as usize] = [(x * 255 / w) as u8, (y * 255 / h) as u8, ((x ^ y) & 255) as u8, 255];
            }
        }
        img
    }

    #[test]
    fn sizes_fit_the_screen() {
        assert_eq!(fit(1280, 720, 128, 512), (128, 72));
        assert_eq!(fit(100, 2000, 128, 512), (26, 512));
        assert_eq!(fit(64, 64, 128, 512), (64, 64));
    }

    #[test]
    fn scaling_averages_areas() {
        let mut img = Image::new(4, 2);
        img.px = alloc::vec![
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [10, 10, 10, 255],
            [10, 10, 10, 255],
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [0, 0, 0, 0],
            [10, 10, 10, 255],
        ];
        let s = scale(&img, 2, 1);
        assert_eq!(s.px, [[128, 128, 128, 255], [10, 10, 10, 191]]);
    }

    #[test]
    fn quantisation_keeps_few_colours_and_cuts_many() {
        let mut img = Image::new(3, 1);
        img.px = alloc::vec![[255, 0, 0, 255], [0, 0, 0, 0], [0, 0, 255, 255]];
        let (idx, pal, t) = quantize(&img, 256);
        assert_eq!(t, Some(2));
        assert_eq!(pal, [[0, 0, 255], [255, 0, 0], [255, 255, 255]]);
        assert_eq!(idx, [1, 2, 0]);
        let (idx, pal, t) = quantize(&photo(64, 64), 16);
        assert_eq!((pal.len(), t), (16, None));
        assert!(idx.iter().all(|&i| i < 16));
    }

    #[test]
    fn a_large_photo_becomes_a_small_one() {
        let big = jpeg::encode(&photo(640, 480), 85);
        let pol = Policy {
            formats: Formats::default().with(Format::Gif).with(Format::Jpeg),
            max_w: 128,
            max_h: 512,
            max_bytes: 6000,
            two_tone: false,
        };
        let o = adapt(&big, &pol).unwrap();
        assert_eq!((o.format, o.w, o.h, o.passed), (Format::Jpeg, 128, 96, false));
        assert!(o.bytes.len() <= 6000);
        assert_eq!(adapt(&big, &pol), Some(o), "the same octets out");
        // GIF only: a GIF
        let pol = Policy {
            formats: Formats::default().with(Format::Gif),
            ..pol
        };
        let o = adapt(&big, &pol).unwrap();
        assert_eq!(o.format, Format::Gif);
        assert!(o.bytes.len() <= 6000);
        // a small GIF passes as it is
        let (idx, pal, t) = quantize(&photo(20, 10), 256);
        let g = gif::encode(20, 10, &idx, &pal, t);
        assert!(adapt(&g, &pol).unwrap().passed);
        assert_eq!(adapt(b"<html>", &pol), None);
    }
}
