// SPDX-License-Identifier: MPL-2.0

//! A TIFF reader for photos (TIFF 6.0, baseline, as press photo banks' Photoshop wrote them): the first image
//! directory, 8 bits a sample, no compression, chunky samples in one or more strips; greyscale
//! (`PhotometricInterpretation` 0 or 1), RGB (2, an extra sample ignored) or CMYK (5, `InkSet` 1), CMYK converted to
//! sRGB through the embedded ICC profile (tag 34675, [`super::icc`]). Anything else is refused with its reason.

use ngfxe_bytes::endian::Order;

use super::icc::{self, CmykToSrgb};
use super::{MAX_DECODED_PIXELS, PictureError};
use crate::image::{Picture, tiff_order};

const IMAGE_WIDTH: u16 = 256;
const IMAGE_LENGTH: u16 = 257;
const BITS_PER_SAMPLE: u16 = 258;
const COMPRESSION: u16 = 259;
const PHOTOMETRIC: u16 = 262;
const STRIP_OFFSETS: u16 = 273;
const SAMPLES_PER_PIXEL: u16 = 277;
const ROWS_PER_STRIP: u16 = 278;
const STRIP_BYTE_COUNTS: u16 = 279;
const PLANAR_CONFIGURATION: u16 = 284;
const INK_SET: u16 = 332;
const ICC_PROFILE: u16 = 34675;

fn err<T>(why: impl Into<String>) -> Result<T, PictureError> {
    Err(PictureError(why.into()))
}

/// The file with its byte order.
struct Reader<'a> {
    b: &'a [u8],
    order: Order,
}

impl Reader<'_> {
    fn u16(&self, at: usize) -> Result<u16, PictureError> {
        self.order.u16(self.b, at).map_or_else(|| err("a TIFF cut short"), Ok)
    }

    fn u32(&self, at: usize) -> Result<u32, PictureError> {
        self.order.u32(self.b, at).map_or_else(|| err("a TIFF cut short"), Ok)
    }
}

/// One directory entry: its tag, type, count and where its values are.
#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    typ: u16,
    count: u32,
    /// The entry's value field (the values themselves when they fit in four bytes).
    field: usize,
}

impl Entry {
    fn size_of(typ: u16) -> usize {
        match typ {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => 0,
        }
    }

    /// Where the values start.
    fn values_at(&self, r: &Reader<'_>) -> Result<usize, PictureError> {
        let bytes = Entry::size_of(self.typ) * self.count as usize;
        if bytes <= 4 {
            Ok(self.field)
        } else {
            Ok(r.u32(self.field)? as usize)
        }
    }

    /// The `i`th value of a SHORT or LONG entry.
    fn uint(&self, r: &Reader<'_>, i: usize) -> Result<u32, PictureError> {
        if i >= self.count as usize {
            return err(format!(
                "TIFF tag {} has {} values, not {}",
                self.tag,
                self.count,
                i + 1
            ));
        }
        let at = self.values_at(r)?;
        match self.typ {
            3 => Ok(u32::from(r.u16(at + 2 * i)?)),
            4 => r.u32(at + 4 * i),
            1 | 7 => {
                r.b.get(at + i)
                    .map(|&v| u32::from(v))
                    .ok_or_else(|| PictureError("a TIFF cut short".into()))
            }
            t => err(format!("TIFF tag {} of type {t} is not a number", self.tag)),
        }
    }

    /// The bytes of an UNDEFINED or BYTE entry.
    fn bytes<'a>(&self, r: &Reader<'a>) -> Result<&'a [u8], PictureError> {
        let at = self.values_at(r)?;
        let n = self.count as usize * Entry::size_of(self.typ);
        r.b.get(at..at + n)
            .ok_or_else(|| PictureError("a TIFF tag's data past the end of the file".into()))
    }
}

/// Decodes a TIFF.
///
/// # Errors
/// What makes the file one this reader does not take.
pub fn decode(b: &[u8]) -> Result<Picture, PictureError> {
    let Some(order) = tiff_order(b) else {
        return err("not a TIFF (no II*/MM* header)");
    };
    let r = Reader { b, order };
    let ifd = r.u32(4)? as usize;
    let n = usize::from(r.u16(ifd)?);
    let mut entries = Vec::with_capacity(n);
    for k in 0..n {
        let e = ifd + 2 + 12 * k;
        entries.push(Entry {
            tag: r.u16(e)?,
            typ: r.u16(e + 2)?,
            count: r.u32(e + 4)?,
            field: e + 8,
        });
    }
    let get = |tag: u16| entries.iter().find(|e| e.tag == tag);
    let num = |tag: u16, default: Option<u32>| -> Result<u32, PictureError> {
        match get(tag) {
            Some(e) => e.uint(&r, 0),
            None => default.ok_or_else(|| PictureError(format!("a TIFF without tag {tag}"))),
        }
    };
    let width = num(IMAGE_WIDTH, None)? as usize;
    let height = num(IMAGE_LENGTH, None)? as usize;
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_DECODED_PIXELS {
        return err(format!("a TIFF of {width} x {height} pixels"));
    }
    let compression = num(COMPRESSION, Some(1))?;
    if compression != 1 {
        return err(format!(
            "a compressed TIFF (compression {compression}): only uncompressed ones are read"
        ));
    }
    let planar = num(PLANAR_CONFIGURATION, Some(1))?;
    if planar != 1 {
        return err("a TIFF with separate planes: only chunky ones are read");
    }
    let spp = num(SAMPLES_PER_PIXEL, Some(1))? as usize;
    if let Some(e) = get(BITS_PER_SAMPLE) {
        for i in 0..(e.count as usize) {
            let bits = e.uint(&r, i)?;
            if bits != 8 {
                return err(format!("a TIFF of {bits} bits a sample: only 8 are read"));
            }
        }
    }
    let photometric = num(PHOTOMETRIC, None)?;
    // the photometric interpretation read: 0 or 1 grey (white or black is zero), 2 RGB, 5 CMYK
    let kind = match (photometric, spp) {
        (0 | 1, s) if s >= 1 => photometric,
        (2, s) if s >= 3 => 2,
        (5, s) if s >= 4 => {
            let ink = num(INK_SET, Some(1))?;
            if ink != 1 {
                return err("a separated TIFF whose inks are not CMYK");
            }
            5
        }
        (p, s) => {
            return err(format!(
                "a TIFF of photometric interpretation {p} with {s} samples a pixel"
            ));
        }
    };
    // the strips, in order, make the rows
    let offsets = get(STRIP_OFFSETS).ok_or_else(|| PictureError("a TIFF without strips".into()))?;
    let counts = get(STRIP_BYTE_COUNTS).ok_or_else(|| PictureError("a TIFF without strip sizes".into()))?;
    let rows_per_strip = (num(ROWS_PER_STRIP, Some(u32::MAX))? as usize).min(height);
    // its samples are the file's own bytes (uncompressed): a count of them the file cannot hold is refused before any
    // room is made for them
    let row_bytes = width * spp;
    if row_bytes.checked_mul(height).is_none_or(|n| n > b.len()) {
        return err("a TIFF whose strips hold fewer rows than it says");
    }
    let mut samples: Vec<u8> = Vec::with_capacity(row_bytes * height);
    for s in 0..(offsets.count as usize) {
        let at = offsets.uint(&r, s)? as usize;
        let len = counts.uint(&r, s)? as usize;
        let rows = rows_per_strip.min(height - samples.len() / row_bytes);
        let want = (rows * row_bytes).min(len);
        let strip = b
            .get(at..at + want)
            .ok_or_else(|| PictureError("a TIFF strip past the end of the file".into()))?;
        samples.extend_from_slice(strip);
        if samples.len() >= row_bytes * height {
            break;
        }
    }
    if samples.len() < row_bytes * height {
        return err("a TIFF whose strips hold fewer rows than it says");
    }
    samples.truncate(row_bytes * height);
    let mut rgb = Vec::with_capacity(width * height * 3);
    match kind {
        0 | 1 => {
            for px in samples.chunks_exact(spp) {
                let v = if kind == 0 { 255 - px[0] } else { px[0] };
                rgb.extend_from_slice(&[v, v, v]);
            }
        }
        2 => {
            for px in samples.chunks_exact(spp) {
                rgb.extend_from_slice(&px[..3]);
            }
        }
        _ => {
            let profile = match get(ICC_PROFILE) {
                Some(e) => icc::CmykProfile::parse(e.bytes(&r)?).ok(),
                None => None,
            };
            let mut conv = CmykToSrgb::new(profile);
            for px in samples.chunks_exact(spp) {
                rgb.extend_from_slice(&conv.convert([px[0], px[1], px[2], px[3]]));
            }
        }
    }
    Picture::new(width, height, rgb).ok_or_else(|| PictureError("a TIFF of the wrong size".into()))
}

/// A synthetic TIFF (the tests' fixture): little-endian, one strip, uncompressed, 8 bits a sample,
/// `photometric` 2 (RGB, three samples) or 5 (CMYK, four), with `icc` embedded when given.
#[cfg(test)]
#[must_use]
fn synthesize(width: u16, height: u16, photometric: u16, samples: &[u8], icc: Option<&[u8]>) -> Vec<u8> {
    let spp: u16 = if photometric == 5 { 4 } else { 3 };
    let mut tags: Vec<(u16, u16, u32, u32)> = vec![
        (IMAGE_WIDTH, 3, 1, u32::from(width)),
        (IMAGE_LENGTH, 3, 1, u32::from(height)),
        (BITS_PER_SAMPLE, 3, u32::from(spp), 0), // values after the directory
        (COMPRESSION, 3, 1, 1),
        (PHOTOMETRIC, 3, 1, u32::from(photometric)),
        (STRIP_OFFSETS, 4, 1, 0),
        (SAMPLES_PER_PIXEL, 3, 1, u32::from(spp)),
        (ROWS_PER_STRIP, 3, 1, u32::from(height)),
        (
            STRIP_BYTE_COUNTS,
            4,
            1,
            u32::try_from(samples.len()).unwrap_or(u32::MAX),
        ),
        (PLANAR_CONFIGURATION, 3, 1, 1),
    ];
    if let Some(p) = icc {
        tags.push((ICC_PROFILE, 7, u32::try_from(p.len()).unwrap_or(u32::MAX), 0));
    }
    let dir_len = 2 + 12 * tags.len() + 4;
    let bits_at = 8 + dir_len;
    let icc_at = bits_at + 2 * usize::from(spp);
    let strip_at = icc_at + icc.map_or(0, <[u8]>::len);
    let mut out = vec![b'I', b'I', 42, 0, 8, 0, 0, 0];
    out.extend_from_slice(&u16::try_from(tags.len()).unwrap_or(0).to_le_bytes());
    for (tag, typ, count, value) in &tags {
        let value = match *tag {
            BITS_PER_SAMPLE => u32::try_from(bits_at).unwrap_or(0),
            STRIP_OFFSETS => u32::try_from(strip_at).unwrap_or(0),
            ICC_PROFILE => u32::try_from(icc_at).unwrap_or(0),
            _ => *value,
        };
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&typ.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        if *typ == 3 && *count == 1 {
            out.extend_from_slice(&u16::try_from(value).unwrap_or(0).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        } else {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    out.extend_from_slice(&[0; 4]);
    for _ in 0..spp {
        out.extend_from_slice(&8u16.to_le_bytes());
    }
    if let Some(p) = icc {
        out.extend_from_slice(p);
    }
    out.extend_from_slice(samples);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_and_naive_cmyk_read() {
        let rgb = [255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30];
        let p = decode(&synthesize(2, 2, 2, &rgb, None)).unwrap();
        assert_eq!((p.width, p.height), (2, 2));
        assert_eq!(p.rgb, rgb);
        // CMYK without a profile: (1 - c)(1 - k)
        let cmyk = [0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 0, 255, 255, 0];
        let p = decode(&synthesize(4, 1, 5, &cmyk, None)).unwrap();
        assert_eq!(p.pixel(0, 0), [255, 255, 255]);
        assert_eq!(p.pixel(1, 0), [0, 255, 255]);
        assert_eq!(p.pixel(2, 0), [0, 0, 0]);
        assert_eq!(p.pixel(3, 0), [255, 0, 0]);
    }

    /// A pixel claiming more samples than the file holds is refused before any room is made.
    #[test]
    fn a_tiff_claiming_more_samples_than_it_holds_is_refused() {
        let mut t = synthesize(2, 2, 2, &[0; 12], None);
        // the directory's seventh entry, SamplesPerPixel, made a LONG
        let e = 8 + 2 + 12 * 6;
        assert_eq!(u16::from_le_bytes([t[e], t[e + 1]]), SAMPLES_PER_PIXEL);
        t[e + 2..e + 4].copy_from_slice(&4u16.to_le_bytes());
        t[e + 8..e + 12].copy_from_slice(&(3u32 << 30).to_le_bytes());
        assert_eq!(
            decode(&t).unwrap_err().0,
            "a TIFF whose strips hold fewer rows than it says"
        );
    }

    #[test]
    fn what_is_not_read_says_why() {
        assert!(decode(b"II*\0").is_err());
        let mut t = synthesize(2, 2, 2, &[0; 12], None);
        t.truncate(t.len() - 5);
        assert!(decode(&t).unwrap_err().0.contains("strip"), "a cut strip is refused");
        // compression 5 (LZW)
        let mut t = synthesize(1, 1, 2, &[0; 3], None);
        let at = 8 + 2 + 12 * 3 + 8;
        t[at] = 5;
        assert!(decode(&t).unwrap_err().0.contains("compressed"));
    }
}
