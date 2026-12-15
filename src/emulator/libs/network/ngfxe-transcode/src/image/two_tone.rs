// SPDX-License-Identifier: MPL-2.0

//! Logos and drawings for a one-bit screen: which pictures are one ([`Drawing::of`]), and the picture scaled to black
//! and white without dots ([`Drawing::scale`]). Every other picture is dithered by the WBMP encoder.

use alloc::vec;
use alloc::vec::Vec;

use super::{Image, c12, wbmp};

const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255; 4];

/// Whether a pixel is black, white or clear.
pub(super) fn is_two_tone(p: &[u8; 4]) -> bool {
    p[3] == 0 || matches!(*p, BLACK | WHITE)
}

/// A logo or a drawing: its pixels' tones and its two main ones, the figure's and the ground's.
pub(super) struct Drawing {
    tones: Vec<u8>,
    w: u32,
    h: u32,
    figure: i64,
    ground: i64,
}

impl Drawing {
    /// `img` when it is a logo or a drawing, by the picture itself \[S\]:
    ///
    /// - it has few colours: in its flat areas (2 × 2 pixels of one of the screens' 4,096 colours) the commonest is the
    ///   ground, and four more make up nine tenths of the rest;
    /// - two tones describe it: they leave at most a quarter of the tones' variance, and are a tenth of the range apart;
    /// - it is not dithered already: at most one pixel in 50 stands out from all four neighbours.
    ///
    /// Of 400 logos drawn 90 to 320 pixels wide as GIF, PNG and JPEG this took 375, and of 705 photographs 9.
    pub(super) fn of(img: &Image) -> Option<Drawing> {
        let tones: Vec<u8> = img.px.iter().map(|&p| wbmp::tone(p)).collect();
        let (ink, paper, ink_px) = two_tones(&tones)?;
        let d = if ink_px * 2 <= tones.len() as u64 {
            (ink, paper)
        } else {
            (paper, ink)
        };
        let d = Drawing {
            tones,
            w: img.w,
            h: img.h,
            figure: d.0,
            ground: d.1,
        };
        (few_colours(img) && !d.is_dithered()).then_some(d)
    }

    fn gap(&self) -> i64 {
        (self.figure - self.ground).abs()
    }

    /// Whether over one pixel in 50 is lighter, or darker, than all four neighbours by a quarter of the figure's
    /// distance from the ground.
    fn is_dithered(&self) -> bool {
        let w = self.w as usize;
        let rows: Vec<&[u8]> = self.tones.chunks_exact(w).collect();
        let lone = |r: &[&[u8]], x: usize| {
            let off = |v: u8| 4 * (i64::from(r[1][x]) - i64::from(v));
            let by = [r[0][x], r[2][x], r[1][x - 1], r[1][x + 1]].map(off);
            by.iter().all(|&d| d > self.gap()) || by.iter().all(|&d| d < -self.gap())
        };
        let dots: usize = rows
            .windows(3)
            .map(|r| (1..w.saturating_sub(1)).filter(|&x| lone(r, x)).count())
            .sum();
        dots * 50 > self.tones.len()
    }

    /// The drawing at `w` × `h` (at most its own size) in black and white, the darker of its two tones black. A pixel
    /// is the figure's where the figure covers at least half of what a line one pixel wide can cover of it, so a line
    /// stays whole wherever it falls.
    pub(super) fn scale(&self, w: u32, h: u32) -> Image {
        // an axis of `from` pixels cut into `to`: for each, the source pixels it covers and how much of each, one being `to`
        let spans = |from: u32, to: u32| -> Vec<Vec<(usize, i64)>> {
            let part = |t: u32, s: u32| ((t + 1) * from).min((s + 1) * to) - (t * from).max(s * to);
            (0..to)
                .map(|t| {
                    let covered = t * from / to..((t + 1) * from).div_ceil(to);
                    covered.map(|s| (s as usize, i64::from(part(t, s)))).collect()
                })
                .collect()
        };
        let (columns, rows) = (spans(self.w, w), spans(self.h, h));
        // the source area under a pixel, and what an upright line covers of it at most, or a level one if that is less
        let area = i64::from(self.w) * i64::from(self.h);
        let line = (i64::from(w) * i64::from(self.h)).min(i64::from(h) * i64::from(self.w));
        let (figure, ground) = if self.figure < self.ground {
            (BLACK, WHITE)
        } else {
            (WHITE, BLACK)
        };
        let mut out = Image::new(w, h);
        for (y, row) in rows.iter().enumerate() {
            for (x, column) in columns.iter().enumerate() {
                let mut sum = 0i64;
                for &(sy, high) in row {
                    for &(sx, wide) in column {
                        sum += i64::from(self.tones[sy * self.w as usize + sx]) * high * wide;
                    }
                }
                let off = (sum - self.ground * area) * (self.figure - self.ground).signum();
                out.px[y * w as usize + x] = if 2 * off >= self.gap() * line { figure } else { ground };
            }
        }
        out
    }
}

/// The two tones that describe `tones` best (Otsu's method: the cut with the most variance between its sides), the
/// darker first, and how many pixels are on the darker side; `None` when they leave over a quarter of the variance or
/// are under 24 apart.
fn two_tones(tones: &[u8]) -> Option<(i64, i64, u64)> {
    let mut n = [0u64; 256];
    for &t in tones {
        n[usize::from(t)] += 1;
    }
    let all = tones.len() as u64;
    let sum: u64 = (0u64..).zip(&n).map(|(t, n)| t * n).sum();
    let squares: u64 = (0u64..).zip(&n).map(|(t, n)| t * t * n).sum();
    let variance = u128::from(all) * u128::from(squares) - u128::from(sum) * u128::from(sum);
    let (mut dark, mut dark_sum) = (0u64, 0u64);
    let mut best = (0u128, 0i64, 0i64, 0u64);
    for (t, &k) in (0u64..).zip(&n) {
        dark += k;
        dark_sum += t * k;
        let light = all - dark;
        if dark == 0 || light == 0 {
            continue;
        }
        let d = u128::from((sum * dark).abs_diff(dark_sum * all));
        let between = d * d / (u128::from(dark) * u128::from(light));
        if between > best.0 {
            let mean = |s: u64, k: u64| ((s + k / 2) / k) as i64;
            best = (between, mean(dark_sum, dark), mean(sum - dark_sum, light), dark);
        }
    }
    let (between, ink, paper, ink_px) = best;
    (between * 4 >= variance * 3 && paper - ink >= 24).then_some((ink, paper, ink_px))
}

/// Whether the flat areas of `img` hold few colours: without the commonest, four make up nine tenths of them.
fn few_colours(img: &Image) -> bool {
    let colours: Vec<u16> = img
        .px
        .iter()
        .map(|&p| if p[3] < 128 { c12(WHITE) } else { c12(p) })
        .collect();
    let mut flat = vec![0u64; 4096];
    let rows: Vec<&[u16]> = colours.chunks_exact(img.w as usize).collect();
    for r in rows.windows(2) {
        for (a, b) in r[0].windows(2).zip(r[1].windows(2)) {
            if a[0] == a[1] && b == a {
                flat[usize::from(a[0])] += 1;
            }
        }
    }
    flat.sort_unstable_by(|a, b| b.cmp(a));
    10 * flat[1..5].iter().sum::<u64>() >= 9 * flat[1..].iter().sum::<u64>()
}

#[cfg(test)]
mod tests {
    use super::super::{Format, Formats, Out, Policy, adapt, decode, gif, jpeg, png, quantize};
    use super::*;

    /// A one-bit screen 83 columns wide.
    const SCREEN: Policy = Policy {
        formats: Formats(0).with(Format::Gif).with(Format::Wbmp),
        max_w: 83,
        max_h: 480,
        max_bytes: 2_796,
        two_tone: true,
    };

    fn picture(w: u32, h: u32, colour: impl Fn(u32, u32) -> [u8; 3]) -> Image {
        let mut img = Image::new(w, h);
        img.px = (0..w * h)
            .map(|k| {
                let [r, g, b] = colour(k % w, k / w);
                [r, g, b, 255]
            })
            .collect();
        img
    }

    fn as_gif(img: &Image) -> Vec<u8> {
        let (idx, pal, t) = quantize(img, 256);
        gif::encode(img.w as u16, img.h as u16, &idx, &pal, t)
    }

    fn as_png(img: &Image) -> Vec<u8> {
        let (idx, pal, t) = quantize(img, 256);
        png::encode(img.w, img.h, &idx, &pal, t)
    }

    /// What the screen gets of `b`: the answer, and its pixels, black as `true`.
    fn sent(b: &[u8]) -> (Out, Vec<Vec<bool>>) {
        let o = adapt(b, &SCREEN).unwrap();
        let img = decode(&o.bytes).unwrap();
        assert!(img.px.iter().all(is_two_tone));
        let rows = img.px.chunks_exact(img.w as usize);
        let rows = rows.map(|r| r.iter().map(|&p| p == BLACK).collect()).collect();
        (o, rows)
    }

    fn percent_black(rows: &[Vec<bool>]) -> usize {
        let black = rows.iter().flatten().filter(|&&b| b).count();
        black * 100 / rows.iter().map(Vec::len).sum::<usize>()
    }

    /// A photograph: soft tones, darker above than below.
    fn photograph(x: u32, y: u32) -> [u8; 3] {
        let v = (60 + y * 150 / 360 + (x / 7 + y / 5) % 23).min(235) as u8;
        [v, v.saturating_add(12), v.saturating_sub(20)]
    }

    #[test]
    fn a_photograph_is_dithered_and_keeps_its_tones() {
        let b = jpeg::encode(&picture(640, 360, photograph), 85);
        let (o, rows) = sent(&b);
        assert_eq!((o.format, o.w, o.h, o.passed), (Format::Wbmp, 83, 47, false));
        let (top, foot) = rows.split_at(23);
        assert!((50..75).contains(&percent_black(top)), "{}", percent_black(top));
        assert!((15..45).contains(&percent_black(foot)), "{}", percent_black(foot));
    }

    /// A disc and a bar on white, in two colours: flat areas of one colour come out as one, at every size and from every
    /// format, and with the two exchanged the disc is white on black.
    #[test]
    fn a_logo_keeps_clean_flat_areas() {
        let logo = |w: u32, ink: [u8; 3], paper: [u8; 3]| {
            picture(w, w * 2 / 5, move |x, y| {
                let (x, y) = (x * 100 / w, y * 100 / w);
                let disc = x.abs_diff(20).pow(2) + y.abs_diff(20).pow(2) <= 15 * 15;
                if disc || ((45..95).contains(&x) && (25..33).contains(&y)) {
                    ink
                } else {
                    paper
                }
            })
        };
        let (red, white) = ([200, 16, 46], [255, 255, 255]);
        for w in [83u32, 96, 200, 320] {
            for (ink, paper, figure) in [(red, white, true), (white, red, false), ([190, 200, 190], white, true)] {
                let img = logo(w, ink, paper);
                for b in [as_gif(&img), as_png(&img)] {
                    let (o, rows) = sent(&b);
                    assert_eq!((o.format, o.w, o.h, o.passed), (Format::Wbmp, 83, 33, false), "{w}");
                    for (y, row) in rows.iter().enumerate() {
                        for (x, &black) in row.iter().enumerate() {
                            let (x, y) = (x * 100 / 83, y * 100 / 83);
                            let from = x.abs_diff(20).pow(2) + y.abs_diff(20).pow(2);
                            if from <= 13 * 13 || ((47..93).contains(&x) && (27..31).contains(&y)) {
                                assert_eq!(black, figure, "{w}: the figure at {x}, {y}");
                            } else if from >= 17 * 17 && !((43..98).contains(&x) && (23..36).contains(&y)) {
                                assert_eq!(black, !figure, "{w}: the ground at {x}, {y}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Each line one pixel wide, upright or level, black on white or white on black, comes out whole: one or two pixels
    /// wide, with the ground between it and the next.
    #[test]
    fn a_line_drawing_keeps_its_lines() {
        for (w, every) in [(96u32, 7u32), (160, 11), (320, 23)] {
            for upright in [true, false] {
                for (ink, paper, figure) in [([0; 3], [255; 3], true), ([255; 3], [0; 3], false)] {
                    let on = |x: u32, y: u32| if upright { x } else { y } % every == 3;
                    let img = picture(w, w / 2, |x, y| if on(x, y) { ink } else { paper });
                    let (o, rows) = sent(&as_gif(&img));
                    assert_eq!((o.w, o.passed), (83, false));
                    let across: Vec<Vec<bool>> = if upright {
                        rows
                    } else {
                        (0..83).map(|x| rows.iter().map(|r| r[x]).collect()).collect()
                    };
                    assert!(across.iter().all(|r| *r == across[0]), "{w}: no dots");
                    let runs: Vec<usize> = across[0]
                        .split(|&b| b != figure)
                        .map(<[bool]>::len)
                        .filter(|&n| n > 0)
                        .collect();
                    let drawn = (if upright { w } else { w / 2 } - 3).div_ceil(every);
                    assert_eq!(runs.len(), drawn as usize, "{w}: every line, upright {upright}");
                    assert!(runs.iter().all(|&n| n <= 2), "{w}: {runs:?}");
                }
            }
        }
    }

    /// Several flat tones, and a picture dithered before, are dithered: two tones wouldn't tell them apart.
    #[test]
    fn several_tones_stay_apart() {
        let steps = picture(160, 40, |x, _| [(x / 20 * 32) as u8; 3]);
        let (_, rows) = sent(&as_gif(&steps));
        let part = |k: usize| {
            percent_black(
                &rows
                    .iter()
                    .map(|r| r[k * 10 + 2..k * 10 + 8].to_vec())
                    .collect::<Vec<_>>(),
            )
        };
        assert!(
            (0..7).all(|k| part(k) > part(k + 1)),
            "{:?}",
            (0..8).map(part).collect::<Vec<_>>()
        );
        let checks = picture(96, 24, |x, y| [if (x + y) % 2 == 0 { 0 } else { 255 }; 3]);
        let (_, rows) = sent(&wbmp::encode(&checks));
        assert!((45..=55).contains(&percent_black(&rows)), "{}", percent_black(&rows));
    }

    /// Black and white that fits passes as it is; a small colour icon is cut; a nearly white one stays
    /// nearly white.
    #[test]
    fn small_pictures() {
        let icon = |ink: [u8; 3]| picture(20, 10, move |x, _| if x < 10 { ink } else { [255; 3] });
        for b in [as_gif(&icon([0; 3])), wbmp::encode(&picture(80, 40, photograph))] {
            let (o, _) = sent(&b);
            assert_eq!((&o.bytes, o.passed), (&b, true));
        }
        for ink in [[200, 0, 0], [255, 255, 0]] {
            let (o, rows) = sent(&as_gif(&icon(ink)));
            assert_eq!((o.format, o.w, o.h, o.passed), (Format::Wbmp, 20, 10, false));
            assert!(rows.iter().all(|r| (0..20).all(|x| r[x] == (x < 10))));
        }
        let (_, rows) = sent(&as_gif(&icon([238; 3])));
        assert!((1..=5).contains(&percent_black(&rows)), "{}", percent_black(&rows));
    }

    #[test]
    fn a_picture_over_the_octets_is_made_smaller() {
        let (o, _) = sent(&jpeg::encode(&picture(83, 480, photograph), 85));
        assert_eq!((o.format, o.w, o.h), (Format::Wbmp, 41, 240));
    }
}
