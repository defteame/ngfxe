// SPDX-License-Identifier: MPL-2.0

//! A picture from a host file, as a camera scene: what `--camera FILE` puts in front of the emulated camera. Four
//! formats, decoded here:
//!
//! - **PNG**: 8- and 16-bit greyscale, grey + alpha, RGB, RGBA, and 1/2/4/8-bit palette; not interlaced. The zlib
//!   stream is inflated by `miniz_oxide` (the workspace's inflater) into exactly the rows' bytes, its header and
//!   Adler-32 checked; a stream zlib refuses (a Huffman code incomplete past a lone one-bit symbol, among the rest) is
//!   refused.
//! - **JPEG**: baseline and progressive, in grey or colour, by `zune-jpeg` without its SIMD features (the same pixels
//!   everywhere), then turned upright by the orientation its EXIF note gives.
//! - **BMP**: uncompressed 24- and 32-bit, bottom-up or top-down.
//! - **PPM**: binary `P6`, maxval 1..65535.
//!
//! Alpha is dropped; a 16-bit channel keeps its high byte. The decoder refuses what it does not read (a truncated
//! file, an interlaced PNG, a bad checksum in the zlib stream) with its reason, never a half picture; its size limits
//! are checked before the pixels are decoded. The camera model
//! shows the picture (centred, cut to the sensor's aspect, area-averaged: `ngfxe-part-camera`'s `ImageScene`).

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{DecompressorOxide, decompress};
use ngfxe_bytes::endian::{be_u32, le_u16, le_u32};

use crate::files::{ReadError, Store};

/// The largest side accepted: far more than any sensor needs, small enough that `w × h × 4` cannot overflow.
pub const MAX_SIDE: u32 = 16_384;

/// The most pixels of a JPEG: a photo of 64 megapixels. Decoding takes up to nine bytes a pixel, 600 MB there.
pub const MAX_JPEG_PIXELS: u64 = 64 << 20;

/// The largest file [`load`] reads (256 MiB).
pub const MAX_FILE: u64 = 256 * 1024 * 1024;

/// A decoded picture: RGB888, row-major.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Pixels per row.
    pub w: u32,
    /// Rows.
    pub h: u32,
    /// `w × h × 3` bytes.
    pub rgb: Vec<u8>,
}

/// A refusal's result code.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImageErrorKind {
    /// The file did not open, or read short.
    Io,
    /// Not what it claims to be.
    Format,
    /// A form the decoder does not read.
    Unsupported,
    /// Out of memory.
    NoMem,
}

/// Why a picture was refused: its code and its words (what `--camera FILE: WHY` prints).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageError {
    /// The code.
    pub kind: ImageErrorKind,
    /// The words printed.
    pub why: String,
}

impl core::fmt::Display for ImageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for ImageError {}

fn fail<T>(kind: ImageErrorKind, why: impl Into<String>) -> Result<T, ImageError> {
    Err(ImageError { kind, why: why.into() })
}

/// A zeroed buffer, or the refusal `out of memory`.
fn zeroed(n: usize) -> Result<Vec<u8>, ImageError> {
    let mut v = Vec::new();
    if v.try_reserve_exact(n).is_err() {
        return fail(ImageErrorKind::NoMem, "out of memory");
    }
    v.resize(n, 0);
    Ok(v)
}

/// The picture's buffer, or its refusal.
fn alloc_rgb(w: u32, h: u32) -> Result<Image, ImageError> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return fail(ImageErrorKind::Format, format!("unsupported size {w}x{h}"));
    }
    Ok(Image {
        w,
        h,
        rgb: zeroed(w as usize * h as usize * 3)?,
    })
}

// ============================================================================================================
// inflate: miniz_oxide's
// ============================================================================================================

/// A zlib stream (RFC 1950) into exactly `out.len()` bytes, its header and Adler-32 checked: `miniz_oxide`'s
/// inflater into the zeroed buffer, which it never grows. A stream that is invalid, that ends short of `out` or that
/// has more to give is refused.
fn zlib_inflate(input: &[u8], out: &mut [u8]) -> bool {
    // the state holds ~10 KB of Huffman tables: on the heap, not a worker's stack
    let mut state = Box::<DecompressorOxide>::default();
    let flags = TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let (status, _, written) = decompress(&mut state, input, out, 0, flags);
    status == TINFLStatus::Done && written == out.len()
}

// ============================================================================================================
// PNG
// ============================================================================================================

fn paeth(a: i32, b: i32, c: i32) -> u8 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

fn png_decode(d: &[u8]) -> Result<Image, ImageError> {
    use ImageErrorKind::{Format, Unsupported};
    let n = d.len();
    let (mut w, mut h, mut depth, mut ctype) = (0u32, 0u32, 0u32, 0u32);
    let mut pal = [0u8; 256 * 3];
    let mut npal = 0usize;
    let mut z: Vec<u8> = Vec::new();
    let (mut seen_ihdr, mut seen_iend) = (false, false);
    let mut pos = 8usize;
    while pos + 12 <= n && !seen_iend {
        let Some(len) = be_u32(d, pos).map(|l| l as usize) else {
            return fail(Format, "PNG chunk runs past the end");
        };
        if len > n - pos - 12 {
            return fail(Format, "PNG chunk runs past the end");
        }
        let ty = &d[pos + 4..pos + 8];
        let body = &d[pos + 8..pos + 8 + len];
        match ty {
            b"IHDR" => {
                if len < 13 {
                    return fail(Format, "short IHDR");
                }
                let (Some(bw), Some(bh)) = (be_u32(body, 0), be_u32(body, 4)) else {
                    return fail(Format, "short IHDR");
                };
                (w, h) = (bw, bh);
                depth = u32::from(body[8]);
                ctype = u32::from(body[9]);
                if body[10] != 0 || body[11] != 0 {
                    return fail(Format, "unknown PNG compression/filter method");
                }
                if body[12] != 0 {
                    return fail(Unsupported, "interlaced PNG is not read");
                }
                seen_ihdr = true;
            }
            b"PLTE" => {
                npal = (len / 3).min(256);
                pal[..npal * 3].copy_from_slice(&body[..npal * 3]);
            }
            b"IDAT" => {
                if z.try_reserve(len).is_err() {
                    return fail(ImageErrorKind::NoMem, "out of memory");
                }
                z.extend_from_slice(body);
            }
            b"IEND" => seen_iend = true,
            _ => {}
        }
        pos += 12 + len;
    }
    if !seen_ihdr || z.is_empty() {
        return fail(Format, "PNG without IHDR or IDAT");
    }
    let chans: u32 = match ctype {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return fail(Format, format!("PNG colour type {ctype}")),
    };
    let depth_ok = match ctype {
        3 => matches!(depth, 1 | 2 | 4 | 8),
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        _ => matches!(depth, 8 | 16),
    };
    if !depth_ok || w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return fail(
            Unsupported,
            format!("PNG {w}x{h}, depth {depth}, type {ctype} is not read"),
        );
    }
    if ctype == 3 && npal == 0 {
        return fail(Format, "palette PNG without PLTE");
    }
    let rowbytes = (w as usize * chans as usize * depth as usize).div_ceil(8);
    let bpp = (chans as usize * depth as usize).div_ceil(8);
    let mut raw = zeroed((rowbytes + 1) * h as usize)?;
    if !zlib_inflate(&z, &mut raw) {
        return fail(Format, "PNG image data does not inflate (or its checksum is wrong)");
    }
    drop(z);
    // unfilter in place
    let stride = rowbytes + 1;
    for y in 0..h as usize {
        let (before, rest) = raw.split_at_mut(y * stride);
        let prev = (y > 0).then(|| &before[(y - 1) * stride + 1..y * stride]);
        let row = &mut rest[..stride];
        let ft = row[0];
        let px = &mut row[1..];
        for i in 0..rowbytes {
            let a = if i >= bpp { i32::from(px[i - bpp]) } else { 0 };
            let b = prev.map_or(0, |p| i32::from(p[i]));
            let c = match prev {
                Some(p) if i >= bpp => i32::from(p[i - bpp]),
                _ => 0,
            };
            px[i] = match ft {
                0 => px[i],
                1 => px[i].wrapping_add(a as u8),
                2 => px[i].wrapping_add(b as u8),
                3 => px[i].wrapping_add(((a + b) >> 1) as u8),
                4 => px[i].wrapping_add(paeth(a, b, c)),
                _ => return fail(Format, format!("PNG filter type {ft}")),
            };
        }
    }
    let mut im = alloc_rgb(w, h)?;
    for y in 0..h as usize {
        let px = &raw[y * stride + 1..(y + 1) * stride];
        for x in 0..w as usize {
            let o = &mut im.rgb[(y * w as usize + x) * 3..(y * w as usize + x) * 3 + 3];
            if depth < 8 {
                // grey or palette, packed
                let bit = x as u32 * depth;
                let v = (u32::from(px[(bit >> 3) as usize]) >> (8 - depth - (bit & 7))) & ((1u32 << depth) - 1);
                if ctype == 3 {
                    let k = if (v as usize) < npal { v as usize } else { 0 };
                    o.copy_from_slice(&pal[k * 3..k * 3 + 3]);
                } else {
                    let g = (v * 255 / ((1u32 << depth) - 1)) as u8;
                    o.fill(g);
                }
                continue;
            }
            let step = (depth / 8) as usize; // 16-bit: the high byte
            let p = &px[x * chans as usize * step..];
            if ctype == 3 {
                let k = if usize::from(p[0]) < npal { usize::from(p[0]) } else { 0 };
                o.copy_from_slice(&pal[k * 3..k * 3 + 3]);
            } else if ctype == 0 || ctype == 4 {
                o.fill(p[0]);
            } else {
                o[0] = p[0];
                o[1] = p[step];
                o[2] = p[2 * step];
            }
        }
    }
    Ok(im)
}

// ============================================================================================================
// JPEG: zune-jpeg's
// ============================================================================================================

#[allow(
    clippy::large_stack_frames,
    reason = "zune-jpeg's decoder is a 29 KB value, made once a picture (a host's stacks are MiBs)"
)]
fn jpeg_decode(d: &[u8]) -> Result<Image, ImageError> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;

    let unread = || ImageError {
        kind: ImageErrorKind::Format,
        why: "a damaged JPEG, or a kind that is not read".to_owned(),
    };
    // strict: a file cut short is refused, where the decoder would fill the rest with grey
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_strict_mode(true)
        .set_max_width(MAX_SIDE as usize)
        .set_max_height(MAX_SIDE as usize);
    let mut j = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(d), options);
    j.decode_headers().map_err(|_| unread())?;
    let info = j.info().ok_or_else(unread)?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if u64::from(w) * u64::from(h) > MAX_JPEG_PIXELS {
        return fail(ImageErrorKind::Format, format!("unsupported size {w}x{h}"));
    }
    let mut im = alloc_rgb(w, h)?;
    if j.output_buffer_size() != Some(im.rgb.len()) {
        return Err(unread());
    }
    j.decode_into(&mut im.rgb).map_err(|_| unread())?;
    upright(im, j.exif().map_or(1, |e| orientation(e)))
}

/// The orientation (tag `0112`) in an EXIF note's first directory, 1 to 8 (Exif 2.3, 4.6.4); 1, upright, where it has
/// none.
fn orientation(exif: &[u8]) -> u16 {
    let big = exif.starts_with(b"MM\0*");
    if !big && !exif.starts_with(b"II*\0") {
        return 1;
    }
    let two = |at: usize| {
        let b = exif.get(at..at.checked_add(2)?)?;
        Some(if big {
            u16::from_be_bytes([b[0], b[1]])
        } else {
            u16::from_le_bytes([b[0], b[1]])
        })
    };
    let first = if big { be_u32(exif, 4) } else { le_u32(exif, 4) };
    let Some((at, entries)) = first.and_then(|at| Some((at as usize, two(at as usize)?))) else {
        return 1;
    };
    // an entry: tag, type (3, a short), count, value
    (0..usize::from(entries))
        .map(|k| at + 2 + 12 * k)
        .find(|&e| two(e) == Some(0x0112) && two(e + 2) == Some(3))
        .and_then(|e| two(e + 8))
        .filter(|o| (1..=8).contains(o))
        .unwrap_or(1)
}

/// The picture as it is to be seen: `orientation` says which way its stored rows and columns run.
fn upright(im: Image, orientation: u16) -> Result<Image, ImageError> {
    if orientation <= 1 {
        return Ok(im);
    }
    let (w, h) = (im.w as usize, im.h as usize);
    // 5 to 8 stand on their side
    let mut out = if orientation >= 5 {
        alloc_rgb(im.h, im.w)?
    } else {
        alloc_rgb(im.w, im.h)?
    };
    let wide = out.w as usize;
    for (k, px) in out.rgb.chunks_exact_mut(3).enumerate() {
        let (x, y) = (k % wide, k / wide);
        let (sx, sy) = match orientation {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            _ => (w - 1 - y, x),
        };
        let at = (sy * w + sx) * 3;
        px.copy_from_slice(&im.rgb[at..at + 3]);
    }
    Ok(out)
}

// ============================================================================================================
// BMP and PPM
// ============================================================================================================

fn bmp_decode(d: &[u8]) -> Result<Image, ImageError> {
    use ImageErrorKind::{Format, Unsupported};
    let n = d.len();
    if n < 54 {
        return fail(Format, "short BMP");
    }
    let (Some(off), Some(hsz), Some(sw), Some(sh), Some(bits), Some(comp)) = (
        le_u32(d, 10),
        le_u32(d, 14),
        le_u32(d, 18),
        le_u32(d, 22),
        le_u16(d, 28),
        le_u32(d, 30),
    ) else {
        return fail(Format, "short BMP");
    };
    let off = off as usize;
    if hsz < 40 {
        return fail(Unsupported, format!("BMP header of {hsz} bytes is not read"));
    }
    let (sw, sh, bits) = (sw as i32, sh as i32, u32::from(bits));
    if (bits != 24 && bits != 32) || comp != 0 {
        return fail(Unsupported, "only uncompressed 24/32-bit BMP is read");
    }
    if sw <= 0 || sh == 0 {
        return fail(Format, "BMP size");
    }
    let w = sw as u32;
    let h = if sh < 0 { (-i64::from(sh)) as u32 } else { sh as u32 };
    let topdown = sh < 0;
    let stride = ((w as u64 * u64::from(bits) / 8) + 3) & !3u64;
    if w > MAX_SIDE || h > MAX_SIDE || off > n || stride * u64::from(h) > (n - off) as u64 {
        return fail(Format, "BMP pixel data runs past the end");
    }
    let stride = stride as usize;
    let mut im = alloc_rgb(w, h)?;
    let bytes = (bits / 8) as usize;
    for y in 0..h as usize {
        let r = if topdown { y } else { h as usize - 1 - y };
        let row = &d[off + stride * r..];
        for x in 0..w as usize {
            let p = &row[x * bytes..];
            let o = (y * w as usize + x) * 3;
            im.rgb[o] = p[2];
            im.rgb[o + 1] = p[1];
            im.rgb[o + 2] = p[0];
        }
    }
    Ok(im)
}

/// A PPM header's number: blanks (space, tab, CR, LF) and `#` comments skipped, then decimal digits (more than
/// 1,000,000 is refused).
fn ppm_num(d: &[u8], pos: &mut usize) -> Option<u32> {
    loop {
        while *pos < d.len() && matches!(d[*pos], b' ' | b'\t' | b'\r' | b'\n') {
            *pos += 1;
        }
        if *pos < d.len() && d[*pos] == b'#' {
            while *pos < d.len() && d[*pos] != b'\n' {
                *pos += 1;
            }
            continue;
        }
        break;
    }
    if *pos >= d.len() || !d[*pos].is_ascii_digit() {
        return None;
    }
    let mut x = 0u32;
    while *pos < d.len() && d[*pos].is_ascii_digit() {
        x = x * 10 + u32::from(d[*pos] - b'0');
        if x > 1_000_000 {
            return None;
        }
        *pos += 1;
    }
    Some(x)
}

fn ppm_decode(d: &[u8]) -> Result<Image, ImageError> {
    use ImageErrorKind::Format;
    let n = d.len();
    let mut pos = 2usize;
    let (Some(w), Some(h), Some(maxv)) = (ppm_num(d, &mut pos), ppm_num(d, &mut pos), ppm_num(d, &mut pos)) else {
        return fail(Format, "bad PPM header");
    };
    if maxv == 0 || maxv > 65_535 || pos >= n {
        return fail(Format, "bad PPM header");
    }
    pos += 1; // the one whitespace byte
    let bps: u64 = if maxv > 255 { 2 } else { 1 };
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) * 3 * bps > (n - pos) as u64 {
        return fail(Format, "PPM pixel data runs past the end");
    }
    let mut im = alloc_rgb(w, h)?;
    for (i, o) in im.rgb.iter_mut().enumerate() {
        let v = if bps == 2 {
            (u32::from(d[pos + 2 * i]) << 8) | u32::from(d[pos + 2 * i + 1])
        } else {
            u32::from(d[pos + i])
        };
        *o = (v * 255 / maxv) as u8;
    }
    Ok(im)
}

/// A picture from a file's bytes: PNG, JPEG, BMP or binary PPM by their first bytes.
///
/// # Errors
///
/// The refusal: its code and its words.
pub fn decode(data: &[u8]) -> Result<Image, ImageError> {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if data.len() >= 8 && data[..8] == PNG_SIG {
        return png_decode(data);
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return jpeg_decode(data);
    }
    if data.len() >= 2 && &data[..2] == b"BM" {
        return bmp_decode(data);
    }
    if data.len() >= 2 && &data[..2] == b"P6" {
        return ppm_decode(data);
    }
    fail(ImageErrorKind::Format, "not a PNG, JPEG, BMP or binary PPM")
}

/// A picture from a file: `cannot open`, `empty or too large` (nothing, or more than 256 MiB), `short read`, or the
/// decoder's refusal.
///
/// # Errors
///
/// The refusal: its code and its words.
pub fn load<S: Store + ?Sized>(store: &S, path: &str) -> Result<Image, ImageError> {
    match store.read(path, Some(MAX_FILE)) {
        Ok(d) if d.is_empty() => fail(ImageErrorKind::Format, "empty or too large"),
        Ok(d) => decode(&d),
        Err(ReadError::Missing | ReadError::CannotOpen) => fail(ImageErrorKind::Io, "cannot open"),
        Err(ReadError::Unread(n)) if n > MAX_FILE => fail(ImageErrorKind::Format, "empty or too large"),
        Err(ReadError::Unread(_)) => fail(ImageErrorKind::Io, "short read"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16×10 RGB picture: every row filter type, one dynamic-Huffman block (made with Python's zlib at level 9;
    /// synthetic, its pixels [`expect_rgb`]).
    const PNG_RGB: [u8; 395] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x10, 0x00, 0x00, 0x00, 0x0A, 0x08, 0x02, 0x00, 0x00, 0x00, 0x32, 0xDC, 0x49, 0xCB, 0x00, 0x00, 0x01,
        0x52, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x95, 0x90, 0xBF, 0x2E, 0x43, 0x01, 0x14, 0xC6, 0x6F, 0x1D, 0x5F,
        0x4F, 0xEF, 0x3D, 0xDA, 0xDB, 0xD3, 0x7B, 0xDB, 0xBA, 0xD1, 0x9E, 0x44, 0xDA, 0x48, 0xA3, 0x69, 0x42, 0x13,
        0xF1, 0x3F, 0x8A, 0x84, 0x41, 0x08, 0x09, 0x96, 0x76, 0xC2, 0x80, 0x45, 0x0C, 0x82, 0x37, 0xE8, 0x24, 0x76,
        0x0F, 0x20, 0x36, 0x9B, 0xD5, 0x20, 0xF1, 0x0C, 0x36, 0x5E, 0xC1, 0x6A, 0xD1, 0x56, 0x62, 0x20, 0x06, 0xC9,
        0x37, 0x9C, 0xE5, 0x3B, 0xBF, 0xFC, 0x3E, 0xC7, 0x71, 0x94, 0x63, 0x9A, 0xEA, 0xD7, 0xAC, 0xAB, 0x85, 0xB4,
        0x96, 0x22, 0x1D, 0x2D, 0xEB, 0xF8, 0xB8, 0x4E, 0x35, 0x74, 0x61, 0x4B, 0x57, 0x0E, 0x74, 0xFD, 0x52, 0xB7,
        0xAF, 0xB5, 0x79, 0xA7, 0x7B, 0x4F, 0x7A, 0xF4, 0xA6, 0x31, 0x92, 0x4E, 0x01, 0x4C, 0x60, 0x80, 0x19, 0xEC,
        0x82, 0x05, 0x9C, 0x04, 0xFB, 0x60, 0x05, 0x07, 0xE0, 0x2C, 0x38, 0x0F, 0x8E, 0xC0, 0x43, 0xE0, 0x22, 0xFA,
        0x48, 0x1C, 0x12, 0x90, 0x78, 0x24, 0x3E, 0x49, 0x48, 0x12, 0x91, 0x18, 0x49, 0x89, 0xA4, 0x42, 0x52, 0x23,
        0xA9, 0x93, 0x4C, 0x92, 0xCC, 0x91, 0x2C, 0x92, 0xAC, 0x90, 0xAC, 0x51, 0x3C, 0xE7, 0x22, 0xEE, 0x75, 0x7F,
        0x26, 0x7C, 0xB8, 0x19, 0x78, 0x21, 0x24, 0x8F, 0x81, 0x08, 0xC9, 0x02, 0x52, 0x06, 0x7F, 0x18, 0xE9, 0x12,
        0x74, 0x04, 0x99, 0x0A, 0x82, 0x2A, 0xC2, 0x5A, 0x7F, 0x97, 0x10, 0x03, 0x91, 0x47, 0xF0, 0x89, 0x43, 0x72,
        0xC3, 0x1E, 0xE7, 0xCF, 0x38, 0xFE, 0xA4, 0xE6, 0xA6, 0x46, 0x8B, 0xB3, 0xCB, 0xE5, 0x46, 0xAB, 0xBA, 0x7A,
        0x56, 0xDF, 0xBC, 0x9A, 0x6E, 0xDE, 0x36, 0x0E, 0x1F, 0x57, 0xCF, 0x5F, 0x36, 0xDA, 0xEF, 0x3B, 0x37, 0xD2,
        0xBA, 0x2F, 0xEF, 0x3F, 0xCF, 0x1F, 0xBF, 0xEE, 0x9E, 0x7E, 0x9C, 0x5C, 0x0C, 0xB6, 0x63, 0x99, 0xA5, 0x8E,
        0xB4, 0x31, 0x19, 0xC3, 0x98, 0x8D, 0x5D, 0x63, 0x31, 0x4E, 0x1A, 0xFB, 0xC6, 0x6A, 0x1C, 0x18, 0x67, 0x8D,
        0xF3, 0xC6, 0x91, 0xF1, 0x90, 0x71, 0xD1, 0xFE, 0x2F, 0x9D, 0xAA, 0x77, 0xA4, 0x7B, 0xB3, 0x25, 0x0A, 0x70,
        0x0D, 0xDE, 0x30, 0xA4, 0x84, 0x81, 0x11, 0x24, 0x2B, 0x48, 0x55, 0xE1, 0xD7, 0x90, 0x1E, 0x83, 0xD6, 0x91,
        0x99, 0x40, 0xF0, 0x80, 0x70, 0xE6, 0xB7, 0xF4, 0x0F, 0xC2, 0x77, 0x16, 0xBF, 0x8E, 0x4F, 0x96, 0x1C, 0x32,
        0xBD, 0x75, 0x89, 0xA8, 0x8B, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    /// A 5×3 4-bit palette picture.
    const PNG_PAL: [u8; 104] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00,
        0x00, 0x05, 0x00, 0x00, 0x00, 0x03, 0x04, 0x03, 0x00, 0x00, 0x00, 0xA9, 0x18, 0xD8, 0xCB, 0x00, 0x00, 0x00,
        0x0F, 0x50, 0x4C, 0x54, 0x45, 0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0xFF, 0x0A, 0x14, 0x1E, 0xC8,
        0x64, 0x32, 0x09, 0x97, 0xDD, 0xCE, 0x00, 0x00, 0x00, 0x14, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x60,
        0x54, 0x76, 0x60, 0x10, 0x32, 0x61, 0x60, 0x50, 0x76, 0x10, 0x00, 0x00, 0x06, 0x64, 0x01, 0x1E, 0x78, 0x6F,
        0x25, 0x4E, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    fn expect_rgb(x: u32, y: u32) -> [u8; 3] {
        [
            ((x * 7 + y * 3) & 255) as u8,
            ((x * x + y * 11) & 255) as u8,
            ((x * y * 5 + 17) & 255) as u8,
        ]
    }

    #[test]
    fn png_dynamic_all_filters() {
        let im = decode(&PNG_RGB).unwrap();
        assert_eq!((im.w, im.h), (16, 10));
        for y in 0..10 {
            for x in 0..16 {
                let o = ((y * 16 + x) * 3) as usize;
                assert_eq!(im.rgb[o..o + 3], expect_rgb(x, y), "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn png_palette() {
        let pal = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [10, 20, 30], [200, 100, 50]];
        let im = decode(&PNG_PAL).unwrap();
        assert_eq!((im.w, im.h), (5, 3));
        for y in 0..3 {
            for x in 0..5 {
                let o = (y * 5 + x) * 3;
                assert_eq!(im.rgb[o..o + 3], pal[(x + y) % 5]);
            }
        }
    }

    #[test]
    fn png_own_writer_round_trips_and_refusals_have_reasons() {
        let rgb: Vec<u8> = (0..7 * 5 * 3u32).map(|i| (i * 37 + 5) as u8).collect();
        let png = crate::png::encode_rgb(&rgb, 7, 5, 1).unwrap();
        let im = decode(&png).unwrap();
        assert_eq!((im.w, im.h), (7, 5));
        assert_eq!(im.rgb, rgb);
        let e = decode(&png[..png.len() / 2]).unwrap_err();
        assert!(!e.why.is_empty());
        let mut broken = PNG_RGB;
        let at = broken.len() - 20; // the Adler-32's last byte: 12 (IEND) + 4 (CRC) + 4 back from the end
        broken[at] ^= 1;
        assert_eq!(decode(&broken).unwrap_err().kind, ImageErrorKind::Format);
        let mut broken = PNG_RGB;
        broken[8 + 8 + 12] = 1; // IHDR interlace = Adam7
        let e = decode(&broken).unwrap_err();
        assert_eq!(e.kind, ImageErrorKind::Unsupported);
        assert_eq!(e.why, "interlaced PNG is not read");
        let e = decode(b"GIF89a").unwrap_err();
        assert_eq!(
            (e.kind, e.why.as_str()),
            (ImageErrorKind::Format, "not a PNG, JPEG, BMP or binary PPM")
        );
    }

    /// A 24 × 16 JPEG of six squares ([`SQUARES`]), its colour at full size (made with Pillow; synthetic).
    const JPEG_PLAIN: [u8; 310] = [
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01,
        0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02, 0x02, 0x03, 0x03, 0x03, 0x03, 0x04,
        0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04, 0x05, 0x0A, 0x07, 0x07, 0x06, 0x08, 0x0C, 0x0A, 0x0C,
        0x0C, 0x0B, 0x0A, 0x0B, 0x0B, 0x0D, 0x0E, 0x12, 0x10, 0x0D, 0x0E, 0x11, 0x0E, 0x0B, 0x0B, 0x10, 0x16, 0x10,
        0x11, 0x13, 0x14, 0x15, 0x15, 0x15, 0x0C, 0x0F, 0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xFF,
        0xDB, 0x00, 0x43, 0x01, 0x03, 0x04, 0x04, 0x05, 0x04, 0x05, 0x09, 0x05, 0x05, 0x09, 0x14, 0x0D, 0x0B, 0x0D,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0xFF, 0xC0, 0x00, 0x11,
        0x08, 0x00, 0x10, 0x00, 0x18, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xFF, 0xC4, 0x00,
        0x16, 0x00, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x09, 0x07, 0x08, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xC4, 0x00, 0x18, 0x01, 0x00, 0x03, 0x01, 0x01, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x09, 0x08, 0x05, 0xFF, 0xC4, 0x00,
        0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00, 0x8A, 0x16, 0xED,
        0xAA, 0xB0, 0x38, 0xE9, 0x14, 0xCF, 0x4A, 0x5A, 0x79, 0x94, 0x84, 0x47, 0x3B, 0x42, 0x13, 0x75, 0x97, 0xE7,
        0xE8, 0x07, 0xFF, 0xD9,
    ];
    /// The same picture, progressive.
    const JPEG_PROGRESSIVE: [u8; 543] = [
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01,
        0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x03, 0x02, 0x02, 0x03, 0x02, 0x02, 0x03, 0x03, 0x03, 0x03, 0x04,
        0x03, 0x03, 0x04, 0x05, 0x08, 0x05, 0x05, 0x04, 0x04, 0x05, 0x0A, 0x07, 0x07, 0x06, 0x08, 0x0C, 0x0A, 0x0C,
        0x0C, 0x0B, 0x0A, 0x0B, 0x0B, 0x0D, 0x0E, 0x12, 0x10, 0x0D, 0x0E, 0x11, 0x0E, 0x0B, 0x0B, 0x10, 0x16, 0x10,
        0x11, 0x13, 0x14, 0x15, 0x15, 0x15, 0x0C, 0x0F, 0x17, 0x18, 0x16, 0x14, 0x18, 0x12, 0x14, 0x15, 0x14, 0xFF,
        0xDB, 0x00, 0x43, 0x01, 0x03, 0x04, 0x04, 0x05, 0x04, 0x05, 0x09, 0x05, 0x05, 0x09, 0x14, 0x0D, 0x0B, 0x0D,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14,
        0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0x14, 0xFF, 0xC2, 0x00, 0x11,
        0x08, 0x00, 0x10, 0x00, 0x18, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xFF, 0xC4, 0x00,
        0x16, 0x00, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x08, 0x06, 0x07, 0xFF, 0xC4, 0x00, 0x18, 0x01, 0x00, 0x03, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x08, 0x07, 0x04, 0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00,
        0x02, 0x10, 0x03, 0x10, 0x00, 0x00, 0x01, 0x89, 0x5B, 0xDA, 0xAC, 0x38, 0xE4, 0x5C, 0xF6, 0x96, 0x79, 0x52,
        0x44, 0x6E, 0xE2, 0x0D, 0xD9, 0x7D, 0xFA, 0x1F, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01,
        0x00, 0x01, 0x05, 0x02, 0x5F, 0xFF, 0xC4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x03, 0x01, 0x01, 0x3F,
        0x01, 0x5F, 0xFF, 0xC4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x02, 0x01, 0x01, 0x3F, 0x01, 0x5F, 0xFF,
        0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x06, 0x3F, 0x02, 0x5F, 0xFF, 0xC4, 0x00, 0x14,
        0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20,
        0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x01, 0x3F, 0x21, 0x5F, 0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00,
        0x02, 0x00, 0x03, 0x00, 0x00, 0x00, 0x10, 0xB1, 0xA9, 0x3F, 0xFF, 0xC4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08,
        0x01, 0x03, 0x01, 0x01, 0x3F, 0x10, 0x5F, 0xFF, 0xC4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x02, 0x01,
        0x01, 0x3F, 0x10, 0x5F, 0xFF, 0xC4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x01, 0x3F, 0x10,
        0x5F, 0xFF, 0xD9,
    ];

    /// Their colours, row by row.
    const SQUARES: [[u8; 3]; 6] = [
        [200, 40, 40],
        [40, 180, 60],
        [50, 60, 210],
        [230, 210, 40],
        [30, 30, 30],
        [220, 220, 220],
    ];

    /// `im` is `columns` squares wide and shows `squares`, by their number in [`SQUARES`], row by row.
    fn shows(im: &Image, columns: usize, squares: [usize; 6]) {
        assert_eq!((im.w as usize, im.h as usize), (8 * columns, 8 * (6 / columns)));
        for (k, px) in im.rgb.chunks_exact(3).enumerate() {
            let (x, y) = (k % (8 * columns), k / (8 * columns));
            let want = SQUARES[squares[y / 8 * columns + x / 8]];
            assert!(
                px.iter().zip(want).all(|(p, w)| p.abs_diff(w) <= 2),
                "{x},{y}: {px:?}, not {want:?}"
            );
        }
    }

    /// `jpeg` with an EXIF note of `orientation` after its first marker, in either byte order.
    fn noted(jpeg: &[u8], orientation: u16, big: bool) -> Vec<u8> {
        let two = |v: u16| if big { v.to_be_bytes() } else { v.to_le_bytes() };
        let four = |v: u32| if big { v.to_be_bytes() } else { v.to_le_bytes() };
        let mut e = b"Exif\0\0".to_vec();
        e.extend_from_slice(if big { b"MM\0*" } else { b"II*\0" });
        e.extend_from_slice(&four(8));
        e.extend_from_slice(&two(2));
        // the picture's width, then its orientation: tag, type, count, value
        for (tag, v) in [(0x0100, 24), (0x0112, orientation)] {
            e.extend_from_slice(&two(tag));
            e.extend_from_slice(&two(3));
            e.extend_from_slice(&four(1));
            e.extend_from_slice(&two(v));
            e.extend_from_slice(&two(0));
        }
        e.extend_from_slice(&four(0));
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&(e.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(&e);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn a_jpeg_is_read_baseline_or_progressive() {
        for jpeg in [&JPEG_PLAIN[..], &JPEG_PROGRESSIVE] {
            shows(&decode(jpeg).unwrap(), 3, [0, 1, 2, 3, 4, 5]);
        }
    }

    /// A photo taken with the phone turned is stored as the sensor saw it, and its note says how to turn it.
    #[test]
    fn a_jpeg_is_turned_as_its_note_says() {
        for (orientation, columns, squares) in [
            (0, 3, [0, 1, 2, 3, 4, 5]),
            (1, 3, [0, 1, 2, 3, 4, 5]),
            (2, 3, [2, 1, 0, 5, 4, 3]),
            (3, 3, [5, 4, 3, 2, 1, 0]),
            (4, 3, [3, 4, 5, 0, 1, 2]),
            (5, 2, [0, 3, 1, 4, 2, 5]),
            (6, 2, [3, 0, 4, 1, 5, 2]),
            (7, 2, [5, 2, 4, 1, 3, 0]),
            (8, 2, [2, 5, 1, 4, 0, 3]),
            (9, 3, [0, 1, 2, 3, 4, 5]),
        ] {
            for big in [false, true] {
                shows(
                    &decode(&noted(&JPEG_PLAIN, orientation, big)).unwrap(),
                    columns,
                    squares,
                );
            }
        }
        // a note cut short anywhere leaves the picture as it is stored
        let note = &noted(&JPEG_PLAIN, 6, true)[12..];
        assert_eq!(orientation(note), 6);
        for n in 0..32 {
            assert_eq!(orientation(&note[..n]), 1, "{n} bytes");
        }
    }

    #[test]
    fn a_damaged_or_enormous_jpeg_is_refused() {
        // cut anywhere: a refusal, never a half picture
        for jpeg in [&JPEG_PLAIN[..], &JPEG_PROGRESSIVE] {
            for n in 0..jpeg.len() - 8 {
                assert!(decode(&jpeg[..n]).is_err(), "{n} of {} bytes", jpeg.len());
            }
            // any byte wrong: a picture or a refusal, never a panic
            for at in 0..jpeg.len() {
                for v in [0x00, 0x7F, 0xFF] {
                    let mut bad = jpeg.to_vec();
                    bad[at] = v;
                    let _ = decode(&bad);
                }
            }
        }
        // the frame's height and width in its header: refused by them, before the pixels are made
        let sof = JPEG_PLAIN.windows(2).position(|m| m == [0xFF, 0xC0]).unwrap();
        for (w, h) in [(0xFFFFu16, 0xFFFFu16), (16_385, 1), (16_384, 16_384), (8192, 8193)] {
            let mut huge = JPEG_PLAIN;
            huge[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
            huge[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
            assert_eq!(decode(&huge).unwrap_err().kind, ImageErrorKind::Format, "{w}x{h}");
        }
    }

    /// The rows of a 1×2 RGB picture: filter 0 then 1 2 3, filter 0 then 4 5 6.
    const ROWS: [u8; 8] = [0, 1, 2, 3, 0, 4, 5, 6];

    /// The refusal of a zlib stream that does not give the rows: one set of words, whatever is wrong with it.
    const NO_INFLATE: &str = "PNG image data does not inflate (or its checksum is wrong)";

    /// A 1×2 truecolour PNG around the zlib stream `z`.
    fn png_around(z: &[u8]) -> Vec<u8> {
        fn chunk(o: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
            o.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let at = o.len();
            o.extend_from_slice(ty);
            o.extend_from_slice(data);
            let crc = ngfxe_digest::crc32(&o[at..]);
            o.extend_from_slice(&crc.to_be_bytes());
        }
        let mut o = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        chunk(&mut o, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        chunk(&mut o, b"IDAT", z);
        chunk(&mut o, b"IEND", &[]);
        o
    }

    /// `raw` as one stored block after the zlib header `head`, then `adler` as its checksum.
    fn stored(head: [u8; 2], raw: &[u8], adler: u32) -> Vec<u8> {
        let n = raw.len() as u16;
        let mut z = head.to_vec();
        z.push(1); // BFINAL, BTYPE 00
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(raw);
        z.extend_from_slice(&adler.to_be_bytes());
        z
    }

    /// Bits as deflate packs them: a field least significant bit first, a Huffman code most significant first.
    #[derive(Default)]
    struct Bits {
        out: Vec<u8>,
        n: u32,
    }

    impl Bits {
        fn bit(&mut self, b: u32) {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= ((b & 1) as u8) << (self.n % 8);
            self.n += 1;
        }
        fn field(&mut self, v: u32, len: u32) {
            for i in 0..len {
                self.bit(v >> i);
            }
        }
        fn code(&mut self, c: u32, len: u32) {
            for i in (0..len).rev() {
                self.bit(c >> i);
            }
        }
    }

    #[test]
    fn a_zlib_stream_that_does_not_give_the_rows_is_refused_in_one_set_of_words() {
        let adler = ngfxe_digest::sum::adler32(&ROWS);
        let im = decode(&png_around(&stored([0x78, 0x01], &ROWS, adler))).unwrap();
        assert_eq!(
            (im.w, im.h, im.rgb.as_slice()),
            (1, 2, &[1, 2, 3, 4, 5, 6][..]),
            "the rows themselves"
        );
        let refused = |z: &[u8], what: &str| {
            let e = decode(&png_around(z)).unwrap_err();
            assert_eq!((e.kind, e.why.as_str()), (ImageErrorKind::Format, NO_INFLATE), "{what}");
        };
        let one_row = &ROWS[..4];
        refused(
            &stored([0x78, 0x01], one_row, ngfxe_digest::sum::adler32(one_row)),
            "a row short",
        );
        let mut more = ROWS.to_vec();
        more.push(7);
        refused(
            &stored([0x78, 0x01], &more, ngfxe_digest::sum::adler32(&more)),
            "a byte more than the rows",
        );
        refused(&stored([0x78, 0x01], &ROWS, adler ^ 1), "a wrong Adler-32");
        refused(&stored([0x78, 0x20], &ROWS, adler), "a preset dictionary");
        refused(&stored([0x78, 0x02], &ROWS, adler), "a header whose check fails");
        refused(&stored([0x79, 0x18], &ROWS, adler), "a method other than deflate");
        let whole = stored([0x78, 0x01], &ROWS, adler);
        refused(&whole[..whole.len() - 1], "the Adler-32 cut");
        refused(&whole[..9], "the block cut");
        // a fixed-code block whose first symbol copies from before the start: length 3 (257, `0000001`), distance 1
        // (`00000`), then the end of block (`0000000`)
        let mut b = Bits::default();
        b.field(1, 1);
        b.field(1, 2);
        b.code(0b000_0001, 7);
        b.code(0, 5);
        b.code(0, 7);
        let mut z = vec![0x78, 0x01];
        z.extend_from_slice(&b.out);
        z.extend_from_slice(&adler.to_be_bytes());
        refused(&z, "a distance before the start");
    }

    /// A Huffman code of one symbol is complete only at one bit (zlib's `inftrees.c`, which the inflater keeps): a
    /// block whose literal/length code is the end of block alone, at two bits, is refused, as zlib refuses it
    /// ("invalid literal/lengths set"), though the stored block after it holds the rows.
    #[test]
    fn a_one_symbol_code_longer_than_a_bit_is_refused() {
        let mut b = Bits::default();
        b.field(0, 1); // not the last block
        b.field(2, 2); // dynamic codes
        b.field(0, 5); // 257 literal/length codes
        b.field(0, 5); // 1 distance code
        b.field(12, 4); // 16 code-length code lengths, in their order 16 17 18 0 8 7 9 6 10 5 11 4 12 3 13 2
        for len in [0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2] {
            b.field(len, 3);
        }
        // the lengths in that code (18 `0`, 0 `10`, 2 `11`): 138 and 118 zeros, the end of block's 2, the distance's 0
        b.code(0, 1);
        b.field(127, 7);
        b.code(0, 1);
        b.field(107, 7);
        b.code(0b11, 2);
        b.code(0b10, 2);
        b.code(0, 2); // the block: its end of block
        b.field(1, 1); // the last block, stored
        b.field(0, 2);
        let mut z = vec![0x78, 0x01];
        z.extend_from_slice(&b.out);
        z.extend_from_slice(&stored([0x78, 0x01], &ROWS, ngfxe_digest::sum::adler32(&ROWS))[3..]);
        let e = decode(&png_around(&z)).unwrap_err();
        assert_eq!((e.kind, e.why.as_str()), (ImageErrorKind::Format, NO_INFLATE));
    }

    #[test]
    fn bmp_and_ppm() {
        // 3x2 BMP, 24-bit, bottom-up, rows padded to 12 bytes
        let mut bmp = vec![0u8; 54 + 24];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[10] = 54;
        bmp[14] = 40;
        bmp[18] = 3;
        bmp[22] = 2;
        bmp[26] = 1;
        bmp[28] = 24;
        for y in 0..2usize {
            for x in 0..3usize {
                let p = 54 + (1 - y) * 12 + x * 3; // file row 0 = the bottom row
                bmp[p] = (10 * x + 1) as u8;
                bmp[p + 1] = (20 * y + 2) as u8;
                bmp[p + 2] = (x + y + 3) as u8;
            }
        }
        let im = decode(&bmp).unwrap();
        assert_eq!((im.w, im.h), (3, 2));
        for y in 0..2usize {
            for x in 0..3usize {
                let o = (y * 3 + x) * 3;
                assert_eq!(
                    im.rgb[o..o + 3],
                    [(x + y + 3) as u8, (20 * y + 2) as u8, (10 * x + 1) as u8]
                );
            }
        }
        let mut ppm = b"P6\n# a comment\n2 1\n255\n".to_vec();
        ppm.extend_from_slice(&[1, 2, 3, 0xFA, 0xFB, 0xFC]);
        let im = decode(&ppm).unwrap();
        assert_eq!(im.w, 2);
        assert_eq!(im.rgb[0], 1);
        assert_eq!(im.rgb[5], 0xFC);
        assert!(decode(&ppm[..ppm.len() - 1]).is_err());
        // a 16-bit PPM scales to 8 bits: v × 255 / maxval
        let mut ppm = b"P6 1 1 1000 ".to_vec();
        ppm.extend_from_slice(&[0x01, 0xF4, 0x03, 0xE8, 0, 0]);
        assert_eq!(decode(&ppm).unwrap().rgb, [127, 255, 0]);
    }

    #[test]
    fn the_refusals_say_their_words() {
        let why = |d: &[u8]| decode(d).unwrap_err().why;
        assert_eq!(why(b"BM"), "short BMP");
        assert_eq!(why(b"P6\n0 1\n255\n"), "PPM pixel data runs past the end");
        assert_eq!(why(b"P6\nx"), "bad PPM header");
        let mut v = PNG_RGB[..33].to_vec(); // the signature and IHDR alone
        v.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]);
        assert_eq!(why(&v), "PNG without IHDR or IDAT");
        let mut v = PNG_RGB.to_vec();
        v[25] = 5; // colour type 5
        assert_eq!(why(&v), "PNG colour type 5");
        let mut v = PNG_RGB.to_vec();
        v[24] = 4; // RGB at 4 bits
        assert_eq!(why(&v), "PNG 16x10, depth 4, type 2 is not read");
    }
}
