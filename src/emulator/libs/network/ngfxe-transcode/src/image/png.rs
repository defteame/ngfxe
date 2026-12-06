// SPDX-License-Identifier: MPL-2.0

//! PNG (ISO/IEC 15948, RFC 2083): decoded (every colour type and bit depth, Adam7 interlacing, `tRNS`), and a paletted
//! image encoded (colour type 3, depth 8, `tRNS` for transparency, filter 0, zlib stored blocks). The gateway sends the
//! phones GIF, not PNG, so no deflate encoder is carried: it would grow the web module.

use alloc::vec;
use alloc::vec::Vec;

use ngfxe_digest::Crc32;

use super::{Error, Image};

const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The image's size, from its `IHDR` alone.
#[must_use]
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 24 || &b[..8] != SIG || &b[12..16] != b"IHDR" {
        return None;
    }
    Some((
        u32::from_be_bytes([b[16], b[17], b[18], b[19]]),
        u32::from_be_bytes([b[20], b[21], b[22], b[23]]),
    ))
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Undoes the filters of `rows` scanlines of `stride` octets, each after its filter octet, with `bpp` octets a pixel
/// (at least 1); appends the raw rows to `out` and returns the octets read.
fn unfilter(data: &[u8], rows: usize, stride: usize, bpp: usize, out: &mut Vec<u8>) -> Result<usize, Error> {
    let mut k = 0usize;
    for y in 0..rows {
        let f = *data.get(k).ok_or(Error::Truncated)?;
        let line = data.get(k + 1..k + 1 + stride).ok_or(Error::Truncated)?;
        k += 1 + stride;
        let row0 = out.len();
        for x in 0..stride {
            let a = if x >= bpp { out[row0 + x - bpp] } else { 0 };
            let b = if y > 0 { out[row0 + x - stride] } else { 0 };
            let c = if y > 0 && x >= bpp {
                out[row0 + x - stride - bpp]
            } else {
                0
            };
            let v = match f {
                0 => line[x],
                1 => line[x].wrapping_add(a),
                2 => line[x].wrapping_add(b),
                3 => line[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => line[x].wrapping_add(paeth(a, b, c)),
                _ => return Err(Error::Bad("PNG filter")),
            };
            out.push(v);
        }
    }
    Ok(k)
}

/// A PNG decoded to RGBA.
///
/// # Errors
///
/// Not a PNG, cut short, a bad header, filter or compressed stream, or no pixels or more than `max_px`.
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    let (w, h) = size(b).ok_or(Error::Bad("not a PNG"))?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > u64::from(max_px) {
        return Err(Error::TooLarge);
    }
    // IHDR's depth, colour type and interlace method (fuzz finding: a file cut inside IHDR panicked)
    let ihdr = b.get(24..29).ok_or(Error::Truncated)?;
    let (depth, ctype, interlace) = (ihdr[0], ihdr[1], ihdr[4]);
    let channels: usize = match ctype {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(Error::Bad("PNG colour type")),
    };
    if !matches!(depth, 1 | 2 | 4 | 8 | 16) {
        return Err(Error::Bad("PNG depth"));
    }
    let mut k = 8usize;
    let mut plte: &[u8] = &[];
    let mut trns: &[u8] = &[];
    let mut idat = Vec::new();
    while k + 8 <= b.len() {
        let n = u32::from_be_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]) as usize;
        let ty = &b[k + 4..k + 8];
        // the length comes from the file: the end is checked so a 32-bit `usize` (wasm32) cannot wrap
        let end = (k + 8).checked_add(n).ok_or(Error::Truncated)?;
        let data = b.get(k + 8..end).ok_or(Error::Truncated)?;
        match ty {
            b"PLTE" => plte = data,
            b"tRNS" => trns = data,
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        k = end + 4;
    }
    let bits = channels * usize::from(depth);
    let bpp = bits.div_ceil(8).max(1);
    let passes: &[(u32, u32, u32, u32)] = if interlace == 1 {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        &[(0, 0, 1, 1)]
    };
    let mut want = 0usize;
    for &(x0, y0, dx, dy) in passes {
        let (pw, ph) = ((w.saturating_sub(x0)).div_ceil(dx), (h.saturating_sub(y0)).div_ceil(dy));
        if pw > 0 && ph > 0 {
            want += ph as usize * (1 + (pw as usize * bits).div_ceil(8));
        }
    }
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, want)
        .map_err(|_| Error::Bad("PNG compressed data"))?;
    let mut img = Image::new(w, h);
    let mut at = 0usize;
    let mut rows = Vec::new();
    for &(x0, y0, dx, dy) in passes {
        let (pw, ph) = ((w.saturating_sub(x0)).div_ceil(dx), (h.saturating_sub(y0)).div_ceil(dy));
        if pw == 0 || ph == 0 {
            continue;
        }
        let stride = (pw as usize * bits).div_ceil(8);
        rows.clear();
        let used = unfilter(
            raw.get(at..).ok_or(Error::Truncated)?,
            ph as usize,
            stride,
            bpp,
            &mut rows,
        )?;
        at += used;
        for py in 0..ph {
            let line = &rows[py as usize * stride..(py as usize + 1) * stride];
            for px in 0..pw {
                let sample = |c: usize| -> u16 {
                    let i = px as usize * channels + c;
                    match depth {
                        16 => u16::from(line[i * 2]) << 8 | u16::from(line[i * 2 + 1]),
                        8 => u16::from(line[i]),
                        d => {
                            let bit = i * usize::from(d);
                            let v = line[bit / 8] >> (8 - usize::from(d) - bit % 8);
                            u16::from(v & ((1u8 << d) - 1))
                        }
                    }
                };
                let to8 = |v: u16| -> u8 {
                    match depth {
                        16 => (v >> 8) as u8,
                        8 => v as u8,
                        d => (u32::from(v) * 255 / ((1u32 << d) - 1)) as u8,
                    }
                };
                let rgba = match ctype {
                    0 => {
                        let v = sample(0);
                        let a = if trns.len() >= 2 && u16::from_be_bytes([trns[0], trns[1]]) == v {
                            0
                        } else {
                            255
                        };
                        let g = to8(v);
                        [g, g, g, a]
                    }
                    2 => {
                        let (r, g, bl) = (sample(0), sample(1), sample(2));
                        let a = if trns.len() >= 6
                            && u16::from_be_bytes([trns[0], trns[1]]) == r
                            && u16::from_be_bytes([trns[2], trns[3]]) == g
                            && u16::from_be_bytes([trns[4], trns[5]]) == bl
                        {
                            0
                        } else {
                            255
                        };
                        [to8(r), to8(g), to8(bl), a]
                    }
                    3 => {
                        let i = usize::from(sample(0));
                        let c = plte.get(i * 3..i * 3 + 3).unwrap_or(&[0, 0, 0]);
                        [c[0], c[1], c[2], trns.get(i).copied().unwrap_or(255)]
                    }
                    4 => {
                        let g = to8(sample(0));
                        [g, g, g, to8(sample(1))]
                    }
                    _ => [to8(sample(0)), to8(sample(1)), to8(sample(2)), to8(sample(3))],
                };
                let (x, y) = (x0 + px * dx, y0 + py * dy);
                img.px[(y * w + x) as usize] = rgba;
            }
        }
    }
    Ok(img)
}

/// Appends a chunk: length, type, data, and the CRC-32 (ISO 3309, `ngfxe_digest::Crc32`) of type and data.
fn chunk(o: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    o.extend_from_slice(&(data.len() as u32).to_be_bytes());
    o.extend_from_slice(ty);
    o.extend_from_slice(data);
    let mut crc = Crc32::new();
    crc.update(ty);
    crc.update(data);
    o.extend_from_slice(&crc.finalize().to_be_bytes());
}

/// `d` as a zlib stream of stored blocks (RFC 1950, RFC 1951 §3.2.4): the header, blocks of at most 65,535 octets,
/// the Adler-32 (`ngfxe_digest::sum::adler32`).
fn zlib_stored(d: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len() + d.len() / 65_535 * 5 + 11);
    o.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = d.chunks(65_535).peekable();
    if chunks.peek().is_none() {
        o.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(c) = chunks.next() {
        o.push(u8::from(chunks.peek().is_none()));
        let n = c.len() as u16;
        o.extend_from_slice(&n.to_le_bytes());
        o.extend_from_slice(&(!n).to_le_bytes());
        o.extend_from_slice(c);
    }
    o.extend_from_slice(&ngfxe_digest::sum::adler32(d).to_be_bytes());
    o
}

/// A paletted image as PNG (colour type 3, depth 8): `w` × `h` indices into `palette`, `transparent` an index shown as
/// the page behind.
#[must_use]
pub fn encode(w: u32, h: u32, idx: &[u8], palette: &[[u8; 3]], transparent: Option<u8>) -> Vec<u8> {
    let mut o = Vec::with_capacity(idx.len() / 2 + 128);
    o.extend_from_slice(SIG);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 3, 0, 0, 0]);
    chunk(&mut o, b"IHDR", &ihdr);
    let pal: Vec<u8> = palette.iter().take(256).flat_map(|c| c.iter().copied()).collect();
    chunk(&mut o, b"PLTE", &pal);
    if let Some(t) = transparent {
        let mut a = vec![255u8; usize::from(t) + 1];
        a[usize::from(t)] = 0;
        chunk(&mut o, b"tRNS", &a);
    }
    let mut raw = Vec::with_capacity(idx.len() + h as usize);
    for row in idx.chunks(w.max(1) as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    chunk(&mut o, b"IDAT", &zlib_stored(&raw));
    chunk(&mut o, b"IEND", &[]);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_encoded_decodes_the_same() {
        let pal: Vec<[u8; 3]> = (0..16u8).map(|i| [i * 16, 255 - i * 16, 7]).collect();
        let idx: Vec<u8> = (0..33u32 * 17).map(|i| (i % 16) as u8).collect();
        let p = encode(33, 17, &idx, &pal, Some(3));
        assert_eq!(size(&p), Some((33, 17)));
        let img = decode(&p, 1 << 20).unwrap();
        for (k, &i) in idx.iter().enumerate() {
            let c = pal[usize::from(i)];
            assert_eq!(img.px[k], [c[0], c[1], c[2], if i == 3 { 0 } else { 255 }]);
        }
    }

    #[test]
    fn filters_and_interlacing_decode() {
        // an RGB image, 8 bits, every filter type in turn, then the same pixels Adam7-interlaced
        let (w, h) = (9u32, 7u32);
        let px = |x: u32, y: u32| [(x * 29) as u8, (y * 37) as u8, ((x + y) * 11) as u8];
        let filtered = |rows: &[(u32, u32, u32, u32)]| -> Vec<u8> {
            let mut raw = Vec::new();
            for &(x0, y0, dx, dy) in rows {
                let (pw, ph) = ((w - x0.min(w)).div_ceil(dx), (h - y0.min(h)).div_ceil(dy));
                let mut prev = vec![0u8; pw as usize * 3];
                for py in 0..ph {
                    let f = (py % 5) as u8;
                    let line: Vec<u8> = (0..pw).flat_map(|px_| px(x0 + px_ * dx, y0 + py * dy)).collect();
                    raw.push(f);
                    for (i, &v) in line.iter().enumerate() {
                        let a = if i >= 3 { line[i - 3] } else { 0 };
                        let b = prev[i];
                        let c = if i >= 3 { prev[i - 3] } else { 0 };
                        raw.push(match f {
                            0 => v,
                            1 => v.wrapping_sub(a),
                            2 => v.wrapping_sub(b),
                            3 => v.wrapping_sub(((u16::from(a) + u16::from(b)) / 2) as u8),
                            _ => v.wrapping_sub(paeth(a, b, c)),
                        });
                    }
                    prev = line;
                }
            }
            raw
        };
        for (interlace, passes) in [
            (0u8, alloc::vec![(0, 0, 1, 1)]),
            (
                1,
                alloc::vec![
                    (0, 0, 8, 8),
                    (4, 0, 8, 8),
                    (0, 4, 4, 8),
                    (2, 0, 4, 4),
                    (0, 2, 2, 4),
                    (1, 0, 2, 2),
                    (0, 1, 1, 2)
                ],
            ),
        ] {
            let mut o = Vec::new();
            o.extend_from_slice(SIG);
            let mut ihdr = Vec::new();
            ihdr.extend_from_slice(&w.to_be_bytes());
            ihdr.extend_from_slice(&h.to_be_bytes());
            ihdr.extend_from_slice(&[8, 2, 0, 0, interlace]);
            chunk(&mut o, b"IHDR", &ihdr);
            chunk(&mut o, b"IDAT", &zlib_stored(&filtered(&passes)));
            chunk(&mut o, b"IEND", &[]);
            let img = decode(&o, 1 << 20).unwrap();
            for y in 0..h {
                for x in 0..w {
                    let c = px(x, y);
                    assert_eq!(
                        img.px[(y * w + x) as usize],
                        [c[0], c[1], c[2], 255],
                        "{interlace} {x},{y}"
                    );
                }
            }
        }
    }
}
