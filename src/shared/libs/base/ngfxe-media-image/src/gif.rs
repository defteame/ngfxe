// SPDX-License-Identifier: MPL-2.0

//! GIF (the GIF89a specification, CompuServe 1990): the first frame on its logical screen, or every frame composed on it
//! with its disposal, its time and the loop count of Netscape's application extension.

use alloc::vec::Vec;

use ngfxe_media::Limits;

use crate::{Error, Frame, Image, Picture};

/// The logical screen's size, from the header alone.
#[must_use]
pub fn size(b: &[u8]) -> Option<(u32, u32)> {
    if !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return None;
    }
    let &[w0, w1, h0, h1] = b.get(6..10)? else { return None };
    Some((
        u32::from(u16::from_le_bytes([w0, w1])),
        u32::from(u16::from_le_bytes([h0, h1])),
    ))
}

struct Reader<'a> {
    b: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (s, rest) = self.b.split_at_checked(n).ok_or(Error::Truncated)?;
        self.b = rest;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        self.take(1)?.first().copied().ok_or(Error::Truncated)
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from(self.u8()?) | u16::from(self.u8()?) << 8)
    }
    /// A colour table, where `packed` says one follows.
    fn table(&mut self, packed: u8) -> Result<Option<&'a [u8]>, Error> {
        if packed & 0x80 == 0 {
            return Ok(None);
        }
        self.take(3 << ((packed & 7) + 1)).map(Some)
    }
    /// Data sub-blocks, concatenated.
    fn blocks(&mut self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        self.each_block(|s| out.extend_from_slice(s))?;
        Ok(out)
    }
    fn each_block(&mut self, mut f: impl FnMut(&'a [u8])) -> Result<(), Error> {
        loop {
            match usize::from(self.u8()?) {
                0 => return Ok(()),
                n => f(self.take(n)?),
            }
        }
    }
}

/// The longest string a code stands for, and the most codes.
const CODES: usize = 4096;

/// LZW's decoder: `data` at minimum code size `min` into at most `n` indices; fewer where the stream is cut short or ends
/// early.
fn lzw(data: &[u8], min: u8, n: usize) -> Result<Vec<u8>, Error> {
    if !(1..=11).contains(&min) {
        return Err(Error::Bad("GIF code size"));
    }
    const BAD: Error = Error::Bad("GIF code");
    let clear = 1u16 << min;
    let eoi = clear + 1;
    // each code's string: the code before its last index, that index, and its first
    let mut table: Vec<(u16, u8, u8)> = (0..CODES).map(|c| (0, c as u8, c as u8)).collect();
    let mut out = Vec::with_capacity(n);
    let mut size = min + 1;
    let mut next = eoi + 1;
    let mut prev: Option<u16> = None;
    let (mut acc, mut bits) = (0u32, 0u8);
    let mut data = data.iter();
    let mut stack = Vec::with_capacity(CODES);
    while out.len() < n {
        while bits < size {
            let Some(&c) = data.next() else {
                return Ok(out); // a stream cut short: what was decoded
            };
            acc |= u32::from(c) << bits;
            bits += 8;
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
                return Err(BAD);
            }
            out.push(code as u8);
            prev = Some(code);
            continue;
        };
        let &(_, _, first) = table.get(usize::from(p)).ok_or(BAD)?;
        let mut c = match code {
            c if c < next => c,
            // the previous string and its first index again
            c if c == next => {
                stack.push(first);
                p
            }
            _ => return Err(BAD),
        };
        // a string is at most as long as the table: a code stands only on codes before it
        while c >= clear {
            let &(before, last, _) = table.get(usize::from(c)).ok_or(BAD)?;
            stack.push(last);
            c = before;
        }
        let head = c as u8;
        stack.push(head);
        out.extend(stack.drain(..).rev().take(n - out.len()));
        if let Some(entry) = table.get_mut(usize::from(next)) {
            *entry = (p, head, first);
            next += 1;
            if next == 1 << size && size < 12 {
                size += 1;
            }
        }
        prev = Some(code);
    }
    Ok(out)
}

/// The rows of an interlaced image in the order they come (four passes: every 8th from 0, every 8th from 4, every 4th
/// from 2, every 2nd from 1).
fn interlaced(h: u32) -> impl Iterator<Item = u32> {
    [(0, 8), (4, 8), (2, 4), (1, 2)]
        .into_iter()
        .flat_map(move |(start, step)| (start..h).step_by(step))
}

/// What a graphic control extension says of the image after it.
#[derive(Clone, Copy, Default)]
struct Control {
    transparent: Option<u8>,
    /// How the image is taken away: 2, its place cleared; 3, what was before it put back; else it stays.
    disposal: u8,
    ms: u32,
}

impl Control {
    fn of(ext: &[u8]) -> Option<Control> {
        let &[packed, t0, t1, index, ..] = ext else { return None };
        Some(Control {
            transparent: (packed & 1 != 0).then_some(index),
            disposal: (packed >> 2) & 7,
            ms: u32::from(u16::from_le_bytes([t0, t1])) * 10,
        })
    }
}

/// Where an image stands on the screen.
#[derive(Clone, Copy)]
struct Place {
    left: u32,
    top: u32,
    w: u32,
    h: u32,
}

/// An image read: its indices as they came, and how they are drawn.
struct Indexed<'a> {
    at: Place,
    rows: Vec<u8>,
    interlaced: bool,
    table: &'a [u8],
}

impl Indexed<'_> {
    /// Its pixels, all of them.
    fn whole(&self) -> bool {
        self.rows.len() as u64 == u64::from(self.at.w) * u64::from(self.at.h)
    }

    /// Draws it on `screen`, but for its `transparent` index.
    fn draw(&self, screen: &mut Image, transparent: Option<u8>) {
        if self.at.w == 0 {
            return;
        }
        let order: Vec<u32> = if self.interlaced {
            interlaced(self.at.h).collect()
        } else {
            (0..self.at.h).collect()
        };
        for (row, y) in self.rows.chunks(self.at.w as usize).zip(order) {
            let Some(out) = line(screen, self.at.left, self.at.top + y) else {
                continue;
            };
            for (p, &c) in out.iter_mut().zip(row) {
                if Some(c) == transparent {
                    continue;
                }
                let t = usize::from(c) * 3;
                if let Some(&[r, g, b]) = self.table.get(t..t + 3) {
                    *p = [r, g, b, 255];
                }
            }
        }
    }
}

/// The screen's pixels from `x` to its end on line `y`.
fn line(screen: &mut Image, x: u32, y: u32) -> Option<&mut [[u8; 4]]> {
    if x >= screen.w || y >= screen.h {
        return None;
    }
    let from = (y * screen.w + x) as usize;
    let to = ((y + 1) * screen.w) as usize;
    screen.px.get_mut(from..to)
}

/// The image after its separator, within `max_px`.
fn image<'a>(r: &mut Reader<'a>, global: &'a [u8], max_px: u32) -> Result<Indexed<'a>, Error> {
    let at = Place {
        left: u32::from(r.u16()?),
        top: u32::from(r.u16()?),
        w: u32::from(r.u16()?),
        h: u32::from(r.u16()?),
    };
    let packed = r.u8()?;
    let table = r.table(packed)?.unwrap_or(global);
    let min = r.u8()?;
    let data = r.blocks()?;
    if at.w * at.h > max_px {
        return Err(Error::TooLarge);
    }
    Ok(Indexed {
        at,
        rows: lzw(&data, min, (at.w * at.h) as usize)?,
        interlaced: packed & 0x40 != 0,
        table,
    })
}

/// The screen's size within `max_px`, and what stands after the header: its colour table, and the blocks.
fn open(b: &[u8], max_px: u32) -> Result<(u32, u32, &[u8], Reader<'_>), Error> {
    let (w, h) = size(b).ok_or(Error::Bad("not a GIF"))?;
    if w == 0 || h == 0 || w * h > max_px {
        return Err(Error::TooLarge);
    }
    let mut r = Reader { b };
    r.take(10)?;
    let packed = r.u8()?;
    r.take(2)?; // the background's index: the screen is transparent instead [S]; the aspect
    let global = r.table(packed)?.unwrap_or_default();
    Ok((w, h, global, r))
}

/// The first frame drawn on its logical screen, transparent outside the frame and at its transparent index.
///
/// # Errors
///
/// Not a GIF, cut short, a code out of range, or no pixels or more than `max_px`.
pub fn decode(b: &[u8], max_px: u32) -> Result<Image, Error> {
    let (w, h, global, mut r) = open(b, max_px)?;
    let mut transparent = None;
    loop {
        match r.u8()? {
            0x21 => {
                let label = r.u8()?;
                let ext = r.blocks()?;
                if label == 0xF9
                    && let Some(t) = Control::of(&ext).and_then(|c| c.transparent)
                {
                    transparent = Some(t);
                }
            }
            0x2C => {
                let found = image(&mut r, global, max_px)?;
                let mut screen = Image::new(w, h);
                found.draw(&mut screen, transparent);
                return Ok(screen);
            }
            _ => return Err(Error::Bad("GIF block")),
        }
    }
}

/// How often it runs by Netscape's application extension, whose count is of the times after the first (0: without end).
fn loops(ext: &[u8]) -> Option<u32> {
    let rest = ext
        .strip_prefix(b"NETSCAPE2.0")
        .or_else(|| ext.strip_prefix(b"ANIMEXTS1.0"))?;
    let &[1, n0, n1, ..] = rest else { return None };
    Some(match u16::from_le_bytes([n0, n1]) {
        0 => 0,
        n => u32::from(n) + 1,
    })
}

/// Every frame as a viewer shows it: each image drawn on what the one before it left. A file that ends early gives the
/// frames before that (its first one as far as it goes) and says so.
///
/// # Errors
///
/// Not a GIF, no frame in it, its first frame's data malformed, or past `limits`.
pub fn frames(b: &[u8], limits: &Limits) -> Result<Picture, Error> {
    let (w, h, global, mut r) = open(b, limits.frame_pixels)?;
    let mut out = Picture {
        width: w,
        height: h,
        frames: Vec::new(),
        loops: 1,
        cut: false,
        mono: false,
    };
    let mut screen = Image::new(w, h);
    let mut control = Control::default();
    // how the last image is taken away before the next is drawn
    let mut before: Option<(Place, u8, Option<Image>)> = None;
    loop {
        let step = match r.u8() {
            Ok(0x21) => extension(&mut r, &mut control, &mut out.loops),
            Ok(0x2C) => {
                let count = u32::try_from(out.frames.len()).unwrap_or(u32::MAX);
                if !limits.file(w, h, count.saturating_add(1)) {
                    return Err(Error::TooLarge);
                }
                image(&mut r, global, limits.frame_pixels).map(|i| {
                    // what is not whole is shown only where there is nothing else
                    if i.whole() || out.frames.is_empty() {
                        out.cut |= !i.whole();
                        dispose(&mut screen, before.take());
                        let kept = (control.disposal == 3).then(|| screen.clone());
                        i.draw(&mut screen, control.transparent);
                        out.frames.push(Frame {
                            image: screen.clone(),
                            ms: control.ms,
                        });
                        before = Some((i.at, control.disposal, kept));
                        control = Control::default();
                    } else {
                        out.cut = true;
                    }
                })
            }
            // its end; or what follows a block is no block, which ends it too
            Ok(0x3B) => return done(out),
            Ok(_) => {
                out.cut = true;
                return done(out);
            }
            Err(e) => Err(e),
        };
        match step {
            Ok(()) => {}
            Err(Error::TooLarge) => return Err(Error::TooLarge),
            Err(e) if out.frames.is_empty() => return Err(e),
            Err(_) => {
                out.cut = true;
                return done(out);
            }
        }
    }
}

/// A picture with a frame in it.
fn done(p: Picture) -> Result<Picture, Error> {
    if p.frames.is_empty() {
        return Err(Error::Bad("GIF without a picture"));
    }
    Ok(p)
}

fn extension(r: &mut Reader<'_>, control: &mut Control, runs: &mut u32) -> Result<(), Error> {
    let label = r.u8()?;
    let ext = r.blocks()?;
    match label {
        0xF9 => *control = Control::of(&ext).unwrap_or_default(),
        0xFF => *runs = loops(&ext).unwrap_or(*runs),
        _ => {}
    }
    Ok(())
}

/// Takes the image before away, as it asked.
fn dispose(screen: &mut Image, last: Option<(Place, u8, Option<Image>)>) {
    match last {
        Some((_, 3, Some(kept))) => *screen = kept,
        Some((at, 2, _)) => {
            for y in at.top..at.top + at.h {
                let Some(out) = line(screen, at.left, y) else { break };
                for p in out.iter_mut().take(at.w as usize) {
                    *p = [0, 0, 0, 0];
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::{decode, frames};
    use crate::{Error, Picture};
    use ngfxe_media::Limits;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];

    /// A GIF of a 4 x 1 screen in red and blue (and two more), its blocks given.
    fn gif(blocks: &[u8]) -> Vec<u8> {
        let mut g = b"GIF89a\x04\x00\x01\x00\x81\x00\x00".to_vec();
        g.extend_from_slice(&[255, 0, 0, 0, 0, 255, 0, 255, 0, 255, 255, 255]);
        g.extend_from_slice(blocks);
        g
    }

    /// An image `w` wide at `left`, every pixel `index`: its codes three bits, a clear before each.
    fn strip(left: u8, w: u8, index: u16) -> Vec<u8> {
        let mut codes: Vec<u16> = Vec::new();
        for _ in 0..w {
            codes.extend([4, index]);
        }
        codes.push(5);
        let (mut acc, mut bits, mut data) = (0u32, 0, Vec::new());
        for c in codes {
            acc |= u32::from(c) << bits;
            bits += 3;
            while bits >= 8 {
                data.push(acc as u8);
                acc >>= 8;
                bits -= 8;
            }
        }
        data.push(acc as u8);
        let mut b = vec![0x2C, left, 0, 0, 0, w, 0, 1, 0, 0, 2, data.len() as u8];
        b.extend_from_slice(&data);
        b.push(0);
        b
    }

    /// A graphic control extension: the disposal, the time in hundredths, the transparent index.
    fn control(disposal: u8, time: u8, transparent: Option<u8>) -> Vec<u8> {
        vec![
            0x21,
            0xF9,
            4,
            disposal << 2 | u8::from(transparent.is_some()),
            time,
            0,
            transparent.unwrap_or(0),
            0,
        ]
    }

    fn read(blocks: &[&[u8]]) -> Result<Picture, Error> {
        frames(&gif(&blocks.concat()), &Limits::PREVIEW)
    }

    fn rows(p: &Picture) -> Vec<Vec<[u8; 4]>> {
        p.frames.iter().map(|f| f.image.px.clone()).collect()
    }

    #[test]
    fn each_frame_is_drawn_on_what_the_one_before_left() {
        let p = read(&[
            &control(1, 10, None),
            &strip(0, 4, 0),
            // cleared after
            &control(2, 20, None),
            &strip(1, 2, 1),
            // put back after
            &control(3, 0, None),
            &strip(0, 1, 1),
            &strip(3, 1, 1),
            b"\x3B",
        ])
        .unwrap();
        assert_eq!(
            rows(&p),
            [
                [RED, RED, RED, RED],
                [RED, BLUE, BLUE, RED],
                [BLUE, CLEAR, CLEAR, RED],
                [RED, CLEAR, CLEAR, BLUE],
            ]
        );
        assert_eq!(p.frames.iter().map(|f| f.ms).collect::<Vec<_>>(), [100, 200, 0, 0]);
        assert!(!p.cut && p.clear());
        assert_eq!(p.loops, 1, "no extension: once");
    }

    #[test]
    fn the_loop_count_is_of_the_times_after_the_first() {
        let ext = |n: u8| [b"\x21\xFF\x0BNETSCAPE2.0\x03\x01".as_slice(), &[n, 0, 0]].concat();
        for (n, runs) in [(0, 0), (3, 4)] {
            let p = read(&[&ext(n), &strip(0, 4, 0), b"\x3B"]).unwrap();
            assert_eq!(p.loops, runs);
        }
    }

    #[test]
    fn a_file_that_ends_early_gives_the_frames_before() {
        let whole = gif(&[strip(0, 4, 0), strip(0, 4, 1), strip(0, 4, 2), vec![0x3B]].concat());
        assert_eq!(frames(&whole, &Limits::PREVIEW).unwrap().frames.len(), 3);
        // inside the third frame's data, and a file without its trailer
        for (n, count) in [(whole.len() - 4, 2), (whole.len() - 1, 3)] {
            let p = frames(&whole[..n], &Limits::PREVIEW).unwrap();
            assert_eq!((p.frames.len(), p.cut), (count, true), "{n}");
        }
        // the first frame as far as it goes
        let mut short = strip(0, 4, 0);
        short.splice(11.., [1, 0x04, 0]);
        let p = read(&[&short, b"\x3B"]).unwrap();
        assert_eq!((rows(&p), p.cut), (vec![vec![RED, CLEAR, CLEAR, CLEAR]], true));
    }

    #[test]
    fn what_holds_no_picture_is_refused() {
        assert_eq!(read(&[b"\x3B"]), Err(Error::Bad("GIF without a picture")));
        assert_eq!(read(&[]), Err(Error::Truncated));
        assert_eq!(frames(b"PNG", &Limits::PREVIEW), Err(Error::Bad("not a GIF")));
        let few = Limits {
            frames: 1,
            ..Limits::PREVIEW
        };
        let two = gif(&[strip(0, 4, 0), strip(0, 4, 1), vec![0x3B]].concat());
        assert_eq!(frames(&two, &few), Err(Error::TooLarge), "past a limit, not in part");
    }

    #[test]
    fn the_first_frame_alone_is_the_animations_first() {
        let g = gif(&[control(0, 0, Some(1)), strip(0, 4, 0), strip(0, 4, 1), vec![0x3B]].concat());
        assert_eq!(
            decode(&g, 1 << 20).unwrap(),
            frames(&g, &Limits::PREVIEW).unwrap().frames[0].image
        );
    }
}
