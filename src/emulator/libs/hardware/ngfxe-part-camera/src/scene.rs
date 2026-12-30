// SPDX-License-Identifier: MPL-2.0

//! The scene: what the sensor sees, a host input rendered at the sensor's size, deterministically
//! (`docs/architecture/machine.md#the-host-side`).
//!
//! It is the built-in test card, [`Scene::Pattern`] \[S\], or a picture the host supplies, [`Scene::Image`], cut and
//! scaled by [`fit`]. The host (`ngfxe-host`) decodes the picture's file; its pixels are the input.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// The test card's bars, left to right: studio-range (235/16) colour bars \[S\].
pub const PATTERN_BARS: [[u8; 3]; 8] = [
    [235, 235, 235],
    [235, 235, 16],
    [16, 235, 235],
    [16, 235, 16],
    [235, 16, 235],
    [235, 16, 16],
    [16, 16, 235],
    [16, 16, 16],
];

/// A picture the host supplies: RGB888, row-major, `w × h`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ImageScene {
    name: String,
    w: u32,
    h: u32,
    rgb: Box<[u8]>,
}

impl ImageScene {
    /// A picture named `name` (the `--camera` path, which the camera's report prints); `None` unless `rgb` holds
    /// `w × h × 3` bytes.
    #[must_use]
    pub fn new(name: &str, w: u32, h: u32, rgb: Box<[u8]>) -> Option<ImageScene> {
        (rgb.len() == w as usize * h as usize * 3).then(|| ImageScene {
            name: name.into(),
            w,
            h,
            rgb,
        })
    }

    /// Its size.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }
}

/// A part of a picture: its first column and row, its width and height.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Part {
    /// The first column.
    pub x: u32,
    /// The first row.
    pub y: u32,
    /// The width.
    pub w: u32,
    /// The height.
    pub h: u32,
}

impl Part {
    /// The middle `w × h` of a picture of `of`.
    #[must_use]
    pub const fn middle(of: (u32, u32), w: u32, h: u32) -> Part {
        Part {
            x: of.0.saturating_sub(w) / 2,
            y: of.1.saturating_sub(h) / 2,
            w,
            h,
        }
    }
}

/// Cuts picture `src` (`sw × sh`, RGB888, row-major) to the output's aspect (the largest centred window) and scales it
/// to `dw × dh` into `dst` by area averaging: each channel's mean over the output pixel's source pixels, rounded half
/// up \[S\]. An output pixel with no source pixel is 0.
pub(crate) fn fit(src: &[u8], sw: u32, sh: u32, dst: &mut [u8], dw: u32, dh: u32) {
    fit_part(
        src,
        (sw, sh),
        dst,
        (dw, dh),
        Part {
            x: 0,
            y: 0,
            w: dw,
            h: dh,
        },
    );
}

/// [`fit`]'s picture of `(dw, dh)`, of which only `part` is made and written to `dst`.
fn fit_part(src: &[u8], (sw, sh): (u32, u32), dst: &mut [u8], (dw, dh): (u32, u32), part: Part) {
    let (mut cw, mut ch) = (sw, sh);
    if u64::from(sw) * u64::from(dh) > u64::from(sh) * u64::from(dw) {
        cw = ((u64::from(sh) * u64::from(dw)) / u64::from(dh)) as u32;
    } else {
        ch = ((u64::from(sw) * u64::from(dh)) / u64::from(dw)) as u32;
    }
    let (cw, ch) = (cw.max(1), ch.max(1));
    let (cx, cy) = (sw.wrapping_sub(cw) / 2, sh.wrapping_sub(ch) / 2);
    // where the source pixels of each output column lie in a row's bytes, all of them between two of its columns
    let columns: Vec<(usize, usize)> = (part.x..part.x + part.w)
        .map(|x| source(x, cx, cw, dw, sw))
        .map(|(from, to)| (from * 3, to * 3))
        .collect();
    let (Some(&(left, _)), Some(&(_, right))) = (columns.first(), columns.last()) else {
        return;
    };
    let single = columns.iter().all(|&(from, to)| to - from == 3);
    let (line, row) = (part.w as usize * 3, sw as usize * 3);
    // the source rows added up, column by column, and the output row they were for
    let mut sums = vec![0u32; right.saturating_sub(left)];
    let mut made: Option<(usize, usize)> = None;
    for n in 0..part.h as usize {
        let (top, bottom) = source(part.y + n as u32, cy, ch, dh, sh);
        let at = n * line;
        if made == Some((top, bottom)) {
            // a picture made larger: the row before it again
            dst.copy_within(at - line..at, at);
            continue;
        }
        made = Some((top, bottom));
        let out = &mut dst[at..at + line];
        if single && bottom - top == 1 {
            let from = &src[top * row..];
            if right - left == line {
                out.copy_from_slice(&from[left..right]);
                continue;
            }
            for (to, &(x, _)) in out.chunks_exact_mut(3).zip(&columns) {
                to.copy_from_slice(&from[x..x + 3]);
            }
            continue;
        }
        sums.fill(0);
        for y in top..bottom {
            for (sum, &c) in sums.iter_mut().zip(&src[y * row + left..y * row + right]) {
                *sum += u32::from(c);
            }
        }
        for (to, &(from, end)) in out.chunks_exact_mut(3).zip(&columns) {
            let count = ((bottom - top) * ((end - from) / 3)) as u64;
            let mut all = [0u64; 3];
            for of in sums[from - left..end - left].chunks_exact(3) {
                for (all, &sum) in all.iter_mut().zip(of) {
                    *all += u64::from(sum);
                }
            }
            for (to, all) in to.iter_mut().zip(all) {
                *to = (all + count / 2).checked_div(count).map_or(0, |x| x as u8); // 0 with no pixel
            }
        }
    }
}

/// The source pixels of output pixel `n` along one side, from the first to before the last: the side has `to` pixels,
/// made of the `cut` source pixels from `from` on, of `most` in all. At least one where the source has it.
fn source(n: u32, from: u32, cut: u32, to: u32, most: u32) -> (usize, usize) {
    let at = |n: u32| from.wrapping_add(((u64::from(n) * u64::from(cut)) / u64::from(to)) as u32);
    let first = at(n);
    let end = at(n + 1).max(first.wrapping_add(1));
    (first.min(most) as usize, end.min(most) as usize)
}

/// What the sensor sees.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Scene {
    /// The built-in test card.
    #[default]
    Pattern,
    /// A picture the host supplied.
    Image(ImageScene),
}

impl Scene {
    /// Its name, as the camera's report prints it: `pattern`, or the picture's.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Scene::Pattern => "pattern",
            Scene::Image(im) => &im.name,
        }
    }

    /// Fills `rgb` (`w × h × 3` bytes, RGB888, row-major) with the scene as the sensor sees it at frame `frame`.
    /// Deterministic.
    pub fn render(&self, frame: u32, w: u32, h: u32, rgb: &mut [u8]) {
        self.render_part(frame, (w, h), Part { x: 0, y: 0, w, h }, rgb);
    }

    /// [`Scene::render`]'s picture of `size`, of which only `part` is made: its bytes fill `rgb`.
    pub fn render_part(&self, frame: u32, size: (u32, u32), part: Part, rgb: &mut [u8]) {
        match self {
            Scene::Pattern => pattern_render(frame, size, part, rgb),
            Scene::Image(im) => fit_part(&im.rgb, (im.w, im.h), rgb, size, part),
        }
    }
}

/// The test card \[S\]: colour bars over the top two thirds, a grey ramp below, and an orange square that runs left and
/// right across the bars, one step a frame.
fn pattern_render(frame: u32, (w, h): (u32, u32), part: Part, rgb: &mut [u8]) {
    let bar_h = h * 2 / 3;
    let sq = if h / 6 != 0 { h / 6 } else { 1 };
    let span = if w > sq { w - sq } else { 1 };
    let phase = frame.wrapping_mul(4) % (2 * span);
    let sx = if phase < span { phase } else { 2 * span - phase };
    let sy = (bar_h / 2).saturating_sub(sq / 2);
    if part.w == 0 {
        return;
    }
    // two rows make all of it, the bars' and the ramp's, and the square goes over them
    let row = |px: &dyn Fn(u32) -> [u8; 3]| (part.x..part.x + part.w).flat_map(px).collect::<Vec<u8>>();
    let bars = row(&|x| PATTERN_BARS[((x * 8) / w) as usize]);
    let ramp = row(&|x| [((x * 255) / if w > 1 { w - 1 } else { 1 }) as u8; 3]);
    let square = sx.max(part.x)..(sx + sq).min(part.x + part.w);
    for (y, out) in (part.y..part.y + part.h).zip(rgb.chunks_exact_mut(part.w as usize * 3)) {
        out.copy_from_slice(if y < bar_h { &bars } else { &ramp });
        if (sy..sy + sq).contains(&y) {
            for x in square.clone() {
                let p = (x - part.x) as usize * 3;
                out[p..p + 3].copy_from_slice(&[255, 128, 0]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    /// A `w × h` RGB888 picture, each pixel `px(x, y)`.
    fn picture(w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut rgb = vec![0u8; w as usize * h as usize * 3];
        for y in 0..h {
            for x in 0..w {
                let p = (y as usize * w as usize + x as usize) * 3;
                rgb[p..p + 3].copy_from_slice(&px(x, y));
            }
        }
        rgb
    }

    /// A part of a scene is that part of the whole one, of the card and of a picture made larger and smaller.
    #[test]
    fn a_part_is_cut_from_the_whole() {
        let photo = ImageScene::new(
            "p",
            40,
            30,
            picture(40, 30, |x, y| [(x * 6) as u8, (y * 8) as u8, (x ^ y) as u8]).into(),
        );
        for scene in [Scene::Pattern, Scene::Image(photo.expect("a picture"))] {
            for size in [(192, 144), (24, 20)] {
                let mut whole = vec![0u8; (size.0 * size.1 * 3) as usize];
                scene.render(7, size.0, size.1, &mut whole);
                let part = Part::middle(size, 17, 11);
                let mut got = vec![0u8; 17 * 11 * 3];
                scene.render_part(7, size, part, &mut got);
                let want = picture(17, 11, |x, y| {
                    let p = (((y + part.y) * size.0 + x + part.x) * 3) as usize;
                    [whole[p], whole[p + 1], whole[p + 2]]
                });
                assert_eq!(got, want, "{} at {size:?}", scene.name());
            }
        }
    }

    /// The scaler makes what its rule says, pixel by pixel: the mean of each output pixel's source pixels, rounded half
    /// up, at least one of them, in the largest centred window of the output's aspect.
    #[test]
    fn the_scaler_keeps_to_its_rule() {
        for (sw, sh) in [(1u32, 1u32), (7, 5), (40, 30), (41, 23), (64, 48)] {
            let src = picture(sw, sh, |x, y| {
                [(x * 91 + y * 37) as u8, (x * y) as u8, ((x * 13) ^ (y * 29)) as u8]
            });
            for (dw, dh) in [
                (1, 1),
                (3, 9),
                (16, 12),
                (17, 11),
                (40, 30),
                (64, 48),
                (80, 60),
                (97, 31),
            ] {
                let (cw, ch) = if sw * dh > sh * dw {
                    (sh * dw / dh, sh)
                } else {
                    (sw, sw * dh / dw)
                };
                let (cw, ch) = (cw.max(1), ch.max(1));
                let (cx, cy) = ((sw - cw) / 2, (sh - ch) / 2);
                let of = |n: u32, from: u32, cut: u32, to: u32| {
                    let first = from + n * cut / to;
                    first..(from + (n + 1) * cut / to).max(first + 1)
                };
                let want = picture(dw, dh, |x, y| {
                    let (mut all, mut count) = ([0u32; 3], 0);
                    for b in of(y, cy, ch, dh).filter(|&b| b < sh) {
                        for a in of(x, cx, cw, dw).filter(|&a| a < sw) {
                            let p = ((b * sw + a) * 3) as usize;
                            (0..3).for_each(|k| all[k] += u32::from(src[p + k]));
                            count += 1;
                        }
                    }
                    all.map(|v| ((v + count / 2) / count) as u8)
                });
                let mut got = vec![0xEEu8; (dw * dh * 3) as usize];
                fit(&src, sw, sh, &mut got, dw, dh);
                assert_eq!(got, want, "{sw} by {sh} to {dw} by {dh}");
            }
        }
    }

    /// The scaler at a VGA sensor's 640 × 480: to 128 × 96 (the same aspect) each output pixel is the mean of its 5 × 5
    /// block; to 640 × 480, the picture itself; to 176 × 144, the largest centred 11:9 window (586 × 480 from column
    /// 27), all of it and nothing outside it.
    #[test]
    fn the_scaler_at_vga() {
        // 5 × 5 blocks of one colour each: the block's column and row
        let src = picture(640, 480, |x, y| [(x / 5) as u8, (y / 5) as u8, 7]);
        let mut dst = vec![0u8; 128 * 96 * 3];
        fit(&src, 640, 480, &mut dst, 128, 96);
        assert_eq!(dst, picture(128, 96, |x, y| [x as u8, y as u8, 7]));

        let mut same = vec![0u8; 640 * 480 * 3];
        fit(&src, 640, 480, &mut same, 640, 480);
        assert_eq!(same, src);

        // red outside the 11:9 window (columns 0..27 and 613..640), blue inside: the cut leaves no red
        let src = picture(640, 480, |x, _| {
            if (27..613).contains(&x) {
                [0, 0, 255]
            } else {
                [255, 0, 0]
            }
        });
        let mut qcif = vec![0u8; 176 * 144 * 3];
        fit(&src, 640, 480, &mut qcif, 176, 144);
        assert!(qcif.chunks(3).all(|p| p == [0, 0, 255]));
        // the window's own first and last columns red: the red shows at both edges
        let src = picture(640, 480, |x, _| {
            if (28..612).contains(&x) {
                [0, 0, 255]
            } else {
                [255, 0, 0]
            }
        });
        fit(&src, 640, 480, &mut qcif, 176, 144);
        assert_ne!(qcif[..3], [0, 0, 255]);
        assert_ne!(qcif[175 * 3..176 * 3], [0, 0, 255]);
    }

    /// The test card, pixel by pixel: the square over the bars, the ramp below them.
    #[test]
    fn the_test_card_keeps_to_its_rule() {
        for (w, h) in [(1u32, 1u32), (16, 9), (128, 96), (161, 121)] {
            for frame in [0, 1, 7, 40, 1000] {
                let (bar_h, sq) = (h * 2 / 3, (h / 6).max(1));
                let span = if w > sq { w - sq } else { 1 };
                let phase = frame * 4 % (2 * span);
                let sx = if phase < span { phase } else { 2 * span - phase };
                let sy = (bar_h / 2).saturating_sub(sq / 2);
                let want = picture(w, h, |x, y| {
                    if (sx..sx + sq).contains(&x) && (sy..sy + sq).contains(&y) {
                        [255, 128, 0]
                    } else if y < bar_h {
                        PATTERN_BARS[(x * 8 / w) as usize]
                    } else {
                        [(x * 255 / (w - 1).max(1)) as u8; 3]
                    }
                });
                let mut got = vec![0u8; (w * h * 3) as usize];
                Scene::Pattern.render(frame, w, h, &mut got);
                assert_eq!(got, want, "{w} by {h}, frame {frame}");
            }
        }
    }

    /// A VGA sensor's test card, cut and scaled to 128 × 96 as the camera does, keeps the card's bars and grey ramp
    /// (frame 0 puts the moving square at the left).
    #[test]
    fn the_test_card_from_a_vga_sensor() {
        let mut vga = vec![0u8; 640 * 480 * 3];
        Scene::Pattern.render(0, 640, 480, &mut vga);
        let mut small = vec![0u8; 128 * 96 * 3];
        fit(&vga, 640, 480, &mut small, 128, 96);
        // row 2 crosses the eight bars, 16 output pixels each
        for (k, bar) in PATTERN_BARS.iter().enumerate() {
            let p = (2 * 128 + k * 16 + 8) * 3;
            assert_eq!(&small[p..p + 3], bar, "bar {k}");
        }
        // the ramp below: grey, darkest at the left, lightest at the right
        let row = &small[90 * 128 * 3..91 * 128 * 3];
        assert!(row.chunks(3).all(|p| p[0] == p[1] && p[1] == p[2]));
        assert!(row[0] < 4 && row[127 * 3] > 251);
    }
}
