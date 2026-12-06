// SPDX-License-Identifier: MPL-2.0

//! A picture file's format and pixel size, as its own header says them (no decoding here: `picture` decodes, behind its
//! feature), and a decoded picture's pixels ([`Picture`], what the decoder gives and the cutout reads). JPEG: the first
//! frame header (`SOF0`–`SOF15` but the `DHT`, `JPG` and `DAC` markers; ITU-T T.81 §B.2.2); PNG: `IHDR` (PNG 3rd ed.
//! §11.2.1); TIFF: the first image directory's `ImageWidth` (256) and `ImageLength` (257) (TIFF 6.0 §2, §8); WebP (RFC
//! 9649): the RIFF container's first chunk — `VP8 `'s key frame header (RFC 6386 §9.1: the start code, then 14 bits of
//! width and of height), `VP8L`'s (the signature `0x2f`, then the width and the height less one, 14 bits each) or
//! `VP8X`'s canvas (24 bits each, less one). A skin's cutout is a WebP with an alpha channel, lossless
//! ([`webp_lossless`] tells the two kinds apart).

use ngfxe_bytes::endian::{Order, be_u16, be_u32, le_u16, le_u24, le_u32};

/// A picture: `width × height` RGB888 pixels in sRGB, row-major, top row first, and their opacity when it has any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    /// Pixels per row.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// `width × height × 3` bytes: each pixel's colour (not premultiplied by its opacity).
    pub rgb: Vec<u8>,
    /// Each pixel's opacity, `width × height` bytes (255 opaque); empty for an opaque picture.
    pub alpha: Vec<u8>,
}

impl Picture {
    /// An opaque picture of `rgb` (`width × height × 3` bytes); `None` when the length does not match.
    #[must_use]
    pub fn new(width: usize, height: usize, rgb: Vec<u8>) -> Option<Picture> {
        (rgb.len() == width.checked_mul(height)?.checked_mul(3)?).then_some(Picture {
            width,
            height,
            rgb,
            alpha: Vec::new(),
        })
    }

    /// A picture of `rgb` and its opacity `alpha` (`width × height` bytes; all 255 kept as an opaque picture); `None`
    /// when a length does not match.
    #[must_use]
    pub fn with_alpha(width: usize, height: usize, rgb: Vec<u8>, alpha: Vec<u8>) -> Option<Picture> {
        let mut p = Picture::new(width, height, rgb)?;
        if alpha.len() != width * height {
            return None;
        }
        if alpha.iter().any(|&a| a != u8::MAX) {
            p.alpha = alpha;
        }
        Some(p)
    }

    /// A picture of interleaved RGBA pixels, 4 bytes each (opacity not premultiplied; all 255 kept as an opaque
    /// picture); `None` when they are not `width × height` pixels.
    #[must_use]
    pub fn from_rgba(width: usize, height: usize, rgba: &[u8]) -> Option<Picture> {
        let n = width.checked_mul(height)?;
        if rgba.len() != n.checked_mul(4)? {
            return None;
        }
        let mut rgb = Vec::with_capacity(n * 3);
        let mut alpha = Vec::with_capacity(n);
        for p in rgba.chunks_exact(4) {
            rgb.extend_from_slice(&p[..3]);
            alpha.push(p[3]);
        }
        Picture::with_alpha(width, height, rgb, alpha)
    }

    /// Whether any pixel is less than opaque.
    #[must_use]
    pub fn has_alpha(&self) -> bool {
        !self.alpha.is_empty()
    }

    /// The opacity at `(x, y)`: 255 for an opaque picture, 0 outside.
    #[must_use]
    pub fn alpha_at(&self, x: usize, y: usize) -> u8 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.alpha.get(y * self.width + x).copied().unwrap_or(u8::MAX)
    }

    /// The pixels as RGBA, 4 bytes each (opacity not premultiplied; 255 for an opaque picture).
    #[must_use]
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height * 4);
        for (i, c) in self.rgb.chunks_exact(3).enumerate() {
            out.extend_from_slice(c);
            out.push(self.alpha.get(i).copied().unwrap_or(u8::MAX));
        }
        out
    }

    /// The pixel at `(x, y)`; black outside.
    #[must_use]
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        if x >= self.width || y >= self.height {
            return [0; 3];
        }
        let p = (y * self.width + x) * 3;
        [self.rgb[p], self.rgb[p + 1], self.rgb[p + 2]]
    }
}

/// A picture file's format.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// JPEG (baseline or progressive).
    Jpeg,
    /// PNG.
    Png,
    /// TIFF: uncompressed, 8 bits a sample, RGB, or CMYK with the ICC profile it embeds (what the desktop reads).
    Tiff,
    /// WebP: lossless (`VP8L`) or lossy (`VP8 `), with an alpha channel or without; one frame (a skin's cutout).
    Webp,
}

impl Format {
    /// Its name in a manifest (`jpeg`, `png`, `tiff`, `webp`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::Tiff => "tiff",
            Format::Webp => "webp",
        }
    }

    /// Whether a picture of it carries transparency (a cutout's: PNG and WebP).
    #[must_use]
    pub fn has_transparency(self) -> bool {
        matches!(self, Format::Png | Format::Webp)
    }

    /// Whether a browser shows it as it is (a TIFF needs a PNG made for it).
    #[must_use]
    pub fn browser_shows(self) -> bool {
        !matches!(self, Format::Tiff)
    }

    /// The format a file's first bytes say, if any.
    #[must_use]
    pub fn sniff(b: &[u8]) -> Option<Format> {
        if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Format::Jpeg)
        } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Format::Png)
        } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
            Some(Format::Tiff)
        } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
            Some(Format::Webp)
        } else {
            None
        }
    }

    /// The pixel size (`[width, height]`) the file's header gives, if it reads as this format.
    #[must_use]
    pub fn size_of(self, b: &[u8]) -> Option<[u32; 2]> {
        match self {
            Format::Jpeg => jpeg_size(b),
            Format::Png => png_size(b),
            Format::Tiff => tiff_size(b),
            Format::Webp => webp_size(b),
        }
    }
}

/// A WebP's first chunk (RFC 9649 §2.7): its FourCC and its payload, if the file is a RIFF `WEBP` container.
fn webp_first(b: &[u8]) -> Option<(&[u8], &[u8])> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WEBP" {
        return None;
    }
    let len = usize::try_from(le_u32(b, 16)?).ok()?;
    Some((b.get(12..16)?, b.get(20..20usize.checked_add(len)?)?))
}

fn webp_size(b: &[u8]) -> Option<[u32; 2]> {
    let (kind, p) = webp_first(b)?;
    let le16 = |at: usize| le_u16(p, at).map(u32::from);
    match kind {
        // a key frame: its tag (3 bytes), the start code 9d 01 2a, then the width and the height (2 bits of scale each)
        b"VP8 " if p.get(3..6)? == [0x9d, 0x01, 0x2a] => Some([le16(6)? & 0x3fff, le16(8)? & 0x3fff]),
        b"VP8L" if *p.first()? == 0x2f => {
            let bits = le_u32(p, 1)?;
            Some([(bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1])
        }
        b"VP8X" => Some([le_u24(p, 4)? + 1, le_u24(p, 7)? + 1]),
        _ => None,
    }
}

/// Whether a WebP is lossless (its image a `VP8L` bitstream) or lossy (`VP8 `, its alpha in an `ALPH` chunk beside);
/// `None` for a file that is not a WebP of one image (an animation's `ANMF` frames, no image chunk).
#[must_use]
pub fn webp_lossless(b: &[u8]) -> Option<bool> {
    let (first, _) = webp_first(b)?;
    let mut at = 12usize;
    // a simple file is its one image chunk; an extended one (`VP8X`) has its image chunk after the others
    while let Some(head) = b.get(at..at + 8) {
        let len = usize::try_from(le_u32(head, 4)?).ok()?;
        match &head[..4] {
            b"VP8L" => return Some(true),
            b"VP8 " => return Some(false),
            b"ANMF" | b"ANIM" => return None,
            _ if first != b"VP8X" => return None,
            _ => {}
        }
        at = at.checked_add(8)?.checked_add(len)?.checked_add(len % 2)?;
    }
    None
}

fn jpeg_size(b: &[u8]) -> Option<[u32; 2]> {
    let mut i = 2;
    loop {
        if *b.get(i)? != 0xFF {
            return None;
        }
        let m = *b.get(i + 1)?;
        if m == 0xFF {
            i += 1; // fill bytes
            continue;
        }
        if matches!(m, 0xD0..=0xD9 | 0x01) {
            i += 2; // markers without a length
            continue;
        }
        let len = usize::from(be_u16(b, i + 2)?);
        if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let h = be_u16(b, i + 5)?;
            let w = be_u16(b, i + 7)?;
            return Some([u32::from(w), u32::from(h)]);
        }
        i += 2 + len;
    }
}

fn png_size(b: &[u8]) -> Option<[u32; 2]> {
    if b.get(12..16)? != b"IHDR" {
        return None;
    }
    Some([be_u32(b, 16)?, be_u32(b, 20)?])
}

/// A TIFF's byte order, from its header (`II*` little-endian, `MM*` big-endian); `None` when it is not a TIFF.
pub(crate) fn tiff_order(b: &[u8]) -> Option<Order> {
    match b.get(..4)? {
        [b'I', b'I', 42, 0] => Some(Order::Little),
        [b'M', b'M', 0, 42] => Some(Order::Big),
        _ => None,
    }
}

fn tiff_size(b: &[u8]) -> Option<[u32; 2]> {
    let order = tiff_order(b)?;
    let u16_at = |o: usize| order.u16(b, o);
    let u32_at = |o: usize| order.u32(b, o);
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let n = usize::from(u16_at(ifd)?);
    let (mut w, mut h) = (None, None);
    for k in 0..n {
        let e = ifd + 2 + 12 * k;
        let tag = u16_at(e)?;
        // SHORT (3) or LONG (4), one value, left-justified in the entry's value field
        let v = match u16_at(e + 2)? {
            3 => u32::from(u16_at(e + 8)?),
            4 => u32_at(e + 8)?,
            _ => continue,
        };
        match tag {
            256 => w = Some(v),
            257 => h = Some(v),
            _ => {}
        }
    }
    Some([w?, h?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_give_their_sizes() {
        // a JPEG's SOI, an APP0 of 4 bytes, SOF0 with height 1020 and width 624
        let mut j = vec![
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x11, 0x08,
        ];
        j.extend_from_slice(&1020u16.to_be_bytes());
        j.extend_from_slice(&624u16.to_be_bytes());
        j.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        assert_eq!(Format::sniff(&j), Some(Format::Jpeg));
        assert_eq!(Format::Jpeg.size_of(&j), Some([624, 1020]));
        // a PNG's signature and IHDR
        let mut p = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        p.extend_from_slice(&800u32.to_be_bytes());
        p.extend_from_slice(&1600u32.to_be_bytes());
        assert_eq!(Format::sniff(&p), Some(Format::Png));
        assert_eq!(Format::Png.size_of(&p), Some([800, 1600]));
        // a little-endian TIFF: one directory of two entries, width SHORT 737, height LONG 1520
        let mut t = b"II*\0\x08\0\0\0".to_vec();
        t.extend_from_slice(&2u16.to_le_bytes());
        for (tag, typ, v) in [(256u16, 3u16, 737u32), (257, 4, 1520)] {
            t.extend_from_slice(&tag.to_le_bytes());
            t.extend_from_slice(&typ.to_le_bytes());
            t.extend_from_slice(&1u32.to_le_bytes());
            t.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(Format::sniff(&t), Some(Format::Tiff));
        assert_eq!(Format::Tiff.size_of(&t), Some([737, 1520]));
        assert_eq!(Format::sniff(b"GIF89a"), None);
        assert_eq!(Format::Png.size_of(&j), None);
        assert!(Format::Jpeg.browser_shows() && !Format::Tiff.browser_shows() && Format::Webp.browser_shows());
        assert_eq!((Format::Tiff.name(), Format::Webp.name()), ("tiff", "webp"));
        assert!(Format::Webp.has_transparency() && Format::Png.has_transparency() && !Format::Jpeg.has_transparency());
    }

    #[test]
    fn rgba_pixels_split_into_colours_and_opacity() {
        let p = Picture::from_rgba(2, 1, &[0, 0, 0, 0, 9, 9, 9, 255]).unwrap();
        assert_eq!((p.rgb, p.alpha), (vec![0, 0, 0, 9, 9, 9], vec![0, 255]));
        let opaque = Picture::from_rgba(1, 1, &[1, 2, 3, 255]).unwrap();
        assert!(!opaque.has_alpha() && opaque.rgba() == [1, 2, 3, 255]);
        assert_eq!(Picture::from_rgba(2, 1, &[0; 7]), None, "not two pixels");
        assert_eq!(Picture::from_rgba(usize::MAX, 2, &[]), None, "too many");
    }

    /// A RIFF `WEBP` container of `chunks`.
    fn riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        for (kind, payload) in chunks {
            body.extend_from_slice(*kind);
            body.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
            body.extend_from_slice(payload);
            if payload.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut f = b"RIFF".to_vec();
        f.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        f.extend_from_slice(&body);
        f
    }

    #[test]
    fn a_webps_header_gives_its_size_and_kind() {
        // lossless: the signature, then 14 bits of width - 1 and of height - 1 (624 x 1020), alpha used
        let bits: u32 = (624 - 1) | ((1020 - 1) << 14) | (1 << 28);
        let mut l = vec![0x2f];
        l.extend_from_slice(&bits.to_le_bytes());
        let lossless = riff(&[(b"VP8L", l.clone())]);
        assert_eq!(Format::sniff(&lossless), Some(Format::Webp));
        assert_eq!(Format::Webp.size_of(&lossless), Some([624, 1020]));
        assert_eq!(webp_lossless(&lossless), Some(true));
        // lossy: a key frame's tag, the start code, 737 x 1520 (scale bits 0)
        let mut v = vec![0x50, 0x2a, 0x00, 0x9d, 0x01, 0x2a];
        v.extend_from_slice(&737u16.to_le_bytes());
        v.extend_from_slice(&1520u16.to_le_bytes());
        let lossy = riff(&[(b"VP8 ", v.clone())]);
        assert_eq!(Format::Webp.size_of(&lossy), Some([737, 1520]));
        assert_eq!(webp_lossless(&lossy), Some(false));
        // extended: the canvas 4096 x 2896, then an ALPH and the lossy image; or the lossless one
        let mut x = vec![0x10, 0, 0, 0];
        x.extend_from_slice(&(4096u32 - 1).to_le_bytes()[..3]);
        x.extend_from_slice(&(2896u32 - 1).to_le_bytes()[..3]);
        let ext = riff(&[(b"VP8X", x.clone()), (b"ALPH", vec![0; 3]), (b"VP8 ", v)]);
        assert_eq!(Format::Webp.size_of(&ext), Some([4096, 2896]));
        assert_eq!(webp_lossless(&ext), Some(false));
        assert_eq!(webp_lossless(&riff(&[(b"VP8X", x.clone()), (b"VP8L", l)])), Some(true));
        assert_eq!(
            webp_lossless(&riff(&[(b"VP8X", x), (b"ANIM", vec![0; 6])])),
            None,
            "an animation"
        );
        assert_eq!(
            Format::Webp.size_of(&riff(&[(b"VP8L", vec![0x2e, 0, 0, 0, 0])])),
            None,
            "no signature"
        );
        assert_eq!(webp_lossless(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(Format::sniff(b"RIFF\0\0\0\0WAVEfmt "), None, "a RIFF of another kind");
    }
}
