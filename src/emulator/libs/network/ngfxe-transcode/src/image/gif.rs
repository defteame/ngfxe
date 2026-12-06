// SPDX-License-Identifier: MPL-2.0

//! GIF (the GIF89a specification, CompuServe 1990): the first frame decoded onto its logical screen, and a paletted
//! image encoded as GIF89a with LZW (variable-length codes from the minimum code size + 1 up to 12 bits, a clear code
//! when the table is full).

use alloc::vec;
use alloc::vec::Vec;

use super::{Error, Image};

/// The logical screen's size, from the header alone.
#[must_use]
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 10 || !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return None;
    }
    Some((
        u32::from(u16::from_le_bytes([b[6], b[7]])),
        u32::from(u16::from_le_bytes([b[8], b[9]])),
    ))
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Result<u8, Error> {
        let v = *self.b.get(self.i).ok_or(Error::Truncated)?;
        self.i += 1;
        Ok(v)
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from(self.u8()?) | u16::from(self.u8()?) << 8)
    }
    fn take(&mut self, n: usize) -> Result<&[u8], Error> {
        let s = self.b.get(self.i..self.i + n).ok_or(Error::Truncated)?;
        self.i += n;
        Ok(s)
    }
    /// Data sub-blocks, concatenated (or skipped when `out` is `None`).
    fn blocks(&mut self, mut out: Option<&mut Vec<u8>>) -> Result<(), Error> {
        loop {
            let n = usize::from(self.u8()?);
            if n == 0 {
                return Ok(());
            }
            let s = self.take(n)?;
            if let Some(o) = out.as_deref_mut() {
                o.extend_from_slice(s);
            }
        }
    }
}

/// LZW's decoder: `data` at minimum code size `min` into at most `n` indices.
fn lzw_decode(data: &[u8], min: u8, n: usize) -> Result<Vec<u8>, Error> {
    if !(1..=11).contains(&min) {
        return Err(Error::Bad("GIF code size"));
    }
    let clear = 1u16 << min;
    let eoi = clear + 1;
    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    let mut first = vec![0u8; 4096];
    for c in 0..clear {
        suffix[usize::from(c)] = c as u8;
        first[usize::from(c)] = c as u8;
    }
    let mut out = Vec::with_capacity(n);
    let mut size = min + 1;
    let mut next = eoi + 1;
    let mut prev: Option<u16> = None;
    let (mut acc, mut bits, mut i) = (0u32, 0u8, 0usize);
    let mut stack = Vec::with_capacity(4096);
    while out.len() < n {
        while bits < size {
            let Some(&c) = data.get(i) else {
                return Ok(out); // a stream cut short: what was decoded
            };
            acc |= u32::from(c) << bits;
            bits += 8;
            i += 1;
        }
        let code = (acc & ((1 << size) - 1)) as u16;
        acc >>= size;
        bits -= size;
        if code == clear {
            size = min + 1;
            next = eoi + 1;
            prev = None;
            continue;
        }
        if code == eoi {
            break;
        }
        let Some(p) = prev else {
            if code >= clear {
                return Err(Error::Bad("GIF code"));
            }
            out.push(code as u8);
            prev = Some(code);
            continue;
        };
        let cur = if code < next {
            code
        } else if code == next {
            // KwKwK: the previous string plus its first index
            stack.push(first[usize::from(p)]);
            p
        } else {
            return Err(Error::Bad("GIF code"));
        };
        let mut c = cur;
        while c >= clear {
            stack.push(suffix[usize::from(c)]);
            c = prefix[usize::from(c)];
        }
        stack.push(c as u8);
        let head = c as u8;
        while let Some(x) = stack.pop() {
            if out.len() < n {
                out.push(x);
            }
        }
        if next < 4096 {
            prefix[usize::from(next)] = p;
            suffix[usize::from(next)] = head;
            first[usize::from(next)] = first[usize::from(p)];
            next += 1;
            if next == 1 << size && size < 12 {
                size += 1;
            }
        }
        prev = Some(code);
    }
    Ok(out)
}

/// The first frame drawn on its logical screen, transparent outside the frame and at its transparent index.
///
/// # Errors
///
/// Not a GIF, cut short, a code out of range, or no pixels or more than `max_px`.
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    let (w, h) = size(b).ok_or(Error::Bad("not a GIF"))?;
    if w == 0 || h == 0 || w * h > max_px {
        return Err(Error::TooLarge);
    }
    let mut r = Reader { b, i: 10 };
    let packed = r.u8()?;
    r.u8()?; // background index: the canvas is transparent instead [S]
    r.u8()?; // aspect
    let mut gct: Vec<u8> = Vec::new();
    if packed & 0x80 != 0 {
        gct = r.take(3 << ((packed & 7) + 1))?.to_vec();
    }
    let mut transparent: Option<u8> = None;
    loop {
        match r.u8()? {
            0x21 => {
                let label = r.u8()?;
                if label == 0xF9 {
                    let mut ext = Vec::new();
                    r.blocks(Some(&mut ext))?;
                    if ext.len() >= 4 && ext[0] & 1 != 0 {
                        transparent = Some(ext[3]);
                    }
                } else {
                    r.blocks(None)?;
                }
            }
            0x2C => {
                let (left, top, fw, fh) = (
                    u32::from(r.u16()?),
                    u32::from(r.u16()?),
                    u32::from(r.u16()?),
                    u32::from(r.u16()?),
                );
                let p = r.u8()?;
                let table = if p & 0x80 != 0 {
                    r.take(3 << ((p & 7) + 1))?.to_vec()
                } else {
                    gct.clone()
                };
                let min = r.u8()?;
                let mut data = Vec::new();
                r.blocks(Some(&mut data))?;
                if fw * fh > max_px {
                    return Err(Error::TooLarge);
                }
                let idx = lzw_decode(&data, min, (fw * fh) as usize)?;
                let mut img = Image::new(w, h);
                let rows: Vec<u32> = if p & 0x40 != 0 {
                    interlaced(fh)
                } else {
                    (0..fh).collect()
                };
                for (k, &y) in rows.iter().enumerate() {
                    for x in 0..fw {
                        let Some(&c) = idx.get(k * fw as usize + x as usize) else {
                            break;
                        };
                        if Some(c) == transparent {
                            continue;
                        }
                        let (cx, cy) = (left + x, top + y);
                        if cx >= w || cy >= h {
                            continue;
                        }
                        let t = usize::from(c) * 3;
                        if let Some(rgb) = table.get(t..t + 3) {
                            img.px[(cy * w + cx) as usize] = [rgb[0], rgb[1], rgb[2], 255];
                        }
                    }
                }
                return Ok(img);
            }
            _ => return Err(Error::Bad("GIF block")),
        }
    }
}

/// The rows of an interlaced image in the order they come (four passes: every 8th from 0, every 8th from 4, every 4th
/// from 2, every 2nd from 1).
fn interlaced(h: u32) -> Vec<u32> {
    let mut v = Vec::with_capacity(h as usize);
    for (start, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
        let mut y = start;
        while y < h {
            v.push(y);
            y += step;
        }
    }
    v
}

/// LZW's encoder: `idx` at minimum code size `min`, as data sub-blocks with the terminator.
fn lzw_encode(idx: &[u8], min: u8) -> Vec<u8> {
    const HSIZE: usize = 5003; // a prime above 4096 × 1.2 (compress's table)
    let clear = 1u32 << min;
    let eoi = clear + 1;
    let mut keys = vec![u32::MAX; HSIZE];
    let mut vals = vec![0u16; HSIZE];
    let mut out = Vec::with_capacity(idx.len() / 2 + 16);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut size = u32::from(min) + 1;
    let mut next = eoi + 1;
    let emit = |out: &mut Vec<u8>, acc: &mut u32, bits: &mut u32, code: u32, size: u32| {
        *acc |= code << *bits;
        *bits += size;
        while *bits >= 8 {
            out.push(*acc as u8);
            *acc >>= 8;
            *bits -= 8;
        }
    };
    emit(&mut out, &mut acc, &mut bits, clear, size);
    let Some((&f, rest)) = idx.split_first() else {
        emit(&mut out, &mut acc, &mut bits, eoi, size);
        if bits > 0 {
            out.push(acc as u8);
        }
        return sub_blocks(&out);
    };
    let mut cur = u32::from(f);
    for &c in rest {
        let key = (cur << 8) | u32::from(c);
        let mut h = (key as usize * 2_654_435_761usize) % HSIZE;
        let found = loop {
            if keys[h] == u32::MAX {
                break None;
            }
            if keys[h] == key {
                break Some(u32::from(vals[h]));
            }
            h = (h + 1) % HSIZE;
        };
        if let Some(code) = found {
            cur = code;
            continue;
        }
        emit(&mut out, &mut acc, &mut bits, cur, size);
        if next < 4096 {
            keys[h] = key;
            vals[h] = next as u16;
            next += 1;
            if next > 1 << size && size < 12 {
                size += 1;
            }
        } else {
            emit(&mut out, &mut acc, &mut bits, clear, size);
            keys.iter_mut().for_each(|k| *k = u32::MAX);
            size = u32::from(min) + 1;
            next = eoi + 1;
        }
        cur = u32::from(c);
    }
    emit(&mut out, &mut acc, &mut bits, cur, size);
    if next == 1 << size && size < 12 {
        size += 1;
    }
    emit(&mut out, &mut acc, &mut bits, eoi, size);
    if bits > 0 {
        out.push(acc as u8);
    }
    sub_blocks(&out)
}

fn sub_blocks(d: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(d.len() + d.len() / 255 + 2);
    for c in d.chunks(255) {
        o.push(c.len() as u8);
        o.extend_from_slice(c);
    }
    o.push(0);
    o
}

/// A paletted image as GIF89a: `w` × `h` indices into `palette` (at most 256 colours), `transparent` an index shown
/// as the page behind.
#[must_use]
pub fn encode(w: u16, h: u16, idx: &[u8], palette: &[[u8; 3]], transparent: Option<u8>) -> Vec<u8> {
    let n = palette.len().clamp(2, 256);
    let mut bits = 1u8;
    while (1usize << bits) < n {
        bits += 1;
    }
    let mut o = Vec::with_capacity(idx.len() / 2 + 64);
    o.extend_from_slice(b"GIF89a");
    o.extend_from_slice(&w.to_le_bytes());
    o.extend_from_slice(&h.to_le_bytes());
    o.push(0x80 | ((bits - 1) << 4) | (bits - 1));
    o.push(0);
    o.push(0);
    for k in 0..1usize << bits {
        o.extend_from_slice(&palette.get(k).copied().unwrap_or([0, 0, 0]));
    }
    if let Some(t) = transparent {
        o.extend_from_slice(&[0x21, 0xF9, 4, 0x01, 0, 0, t, 0]);
    }
    o.push(0x2C);
    o.extend_from_slice(&[0, 0, 0, 0]);
    o.extend_from_slice(&w.to_le_bytes());
    o.extend_from_slice(&h.to_le_bytes());
    o.push(0);
    let min = bits.max(2);
    o.push(min);
    o.extend_from_slice(&lzw_encode(idx, min));
    o.push(0x3B);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_specifications_sample_decodes() {
        // the classic 10 x 10 sample (GIF89a, four colours, the well-known LZW worked example)
        let g: &[u8] = &[
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x0A, 0x00, 0x0A, 0x00, 0x91, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00,
            0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x21, 0xF9, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00,
            0x00, 0x00, 0x0A, 0x00, 0x0A, 0x00, 0x00, 0x02, 0x16, 0x8C, 0x2D, 0x99, 0x87, 0x2A, 0x1C, 0xDC, 0x33, 0xA0,
            0x02, 0x75, 0xEC, 0x95, 0xFA, 0xA8, 0xDE, 0x60, 0x8C, 0x04, 0x91, 0x4C, 0x01, 0x00, 0x3B,
        ];
        let img = decode(g, 1 << 20).unwrap();
        assert_eq!((img.w, img.h), (10, 10));
        // row 0: 1 1 1 1 1 2 2 2 2 2 (red then blue), row 3: 1 1 1 0 0 0 0 2 2 2
        let row = |y: u32| -> Vec<[u8; 4]> { (0..10).map(|x| img.px[(y * 10 + x) as usize]).collect() };
        let (r, b, wh) = ([255, 0, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]);
        assert_eq!(row(0), [r, r, r, r, r, b, b, b, b, b]);
        assert_eq!(row(3), [r, r, r, wh, wh, wh, wh, b, b, b]);
        assert_eq!(row(9), [b, b, b, b, b, r, r, r, r, r]);
    }

    #[test]
    fn what_is_encoded_decodes_the_same() {
        let (w, h) = (37u16, 23u16);
        let pal: Vec<[u8; 3]> = (0..=255u8).map(|i| [i, 255 - i, i / 2]).collect();
        let idx: Vec<u8> = (0..u32::from(w) * u32::from(h))
            .map(|i| ((i * 7 + i / 37) % 251) as u8)
            .collect();
        let g = encode(w, h, &idx, &pal, None);
        let img = decode(&g, 1 << 20).unwrap();
        for (k, &i) in idx.iter().enumerate() {
            let c = pal[usize::from(i)];
            assert_eq!(img.px[k], [c[0], c[1], c[2], 255], "pixel {k}");
        }
        // a large flat image fills the table and clears it
        let big = vec![3u8; 300 * 300];
        let small: Vec<[u8; 3]> = alloc::vec![[0; 3], [1; 3], [2; 3], [9; 3]];
        let g = encode(300, 300, &big, &small, Some(0));
        let img = decode(&g, 1 << 20).unwrap();
        assert!(img.px.iter().all(|&p| p == [9, 9, 9, 255]));
        let noise: Vec<u8> = (0..200u32 * 200)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let g = encode(200, 200, &noise, &pal, None);
        let img = decode(&g, 1 << 20).unwrap();
        assert!(noise.iter().zip(&img.px).all(|(&i, p)| p[0] == pal[usize::from(i)][0]));
    }
}
