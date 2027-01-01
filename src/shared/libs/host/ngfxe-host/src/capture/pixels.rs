// SPDX-License-Identifier: MPL-2.0

//! A capture device's pixels to RGB888, top row first, shrunk on the way by a whole factor (each output pixel the
//! mean of a `k × k` block): what a camera hands over at 1080p is 3 × 3 blocks of what the phone's 352 × 288 sensor
//! needs at most, and the session does the exact cut and area average itself (`ngfxe-emu-session`'s `live`).
//!
//! The YCbCr formats are read as BT.601 with limited range (Y 16..235), what capture devices and OBS's virtual camera
//! give by default, but for [`Layout::J420`]; integer arithmetic. A camera that turns with the device it is in gives
//! its pictures as it lies there: [`turned`] sets them upright.

/// The layouts a capture device may give (DirectShow's subtypes, V4L2's and AVFoundation's alike).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Layout {
    /// 4:2:0, a Y plane then interleaved U, V at half size (`NV12`).
    Nv12,
    /// 4:2:0, a Y plane then a U plane then a V plane at half size (`I420`, `IYUV`).
    I420,
    /// [`Layout::I420`] with full range (Y 0..255, JFIF's): what Android's cameras give.
    J420,
    /// 4:2:2 packed Y0 U Y1 V (`YUY2`, `YUYV`).
    Yuy2,
    /// B, G, R a pixel, rows bottom-up and padded to four bytes (a DIB, DirectShow's `RGB24`).
    Bgr24BottomUp,
    /// B, G, R, x a pixel, rows bottom-up (DirectShow's `RGB32`).
    Bgrx32BottomUp,
}

impl Layout {
    /// The bytes a `w × h` picture takes.
    #[must_use]
    pub fn size(self, w: usize, h: usize) -> usize {
        match self {
            Layout::Nv12 | Layout::I420 | Layout::J420 => w * h + 2 * (w.div_ceil(2) * h.div_ceil(2)),
            Layout::Yuy2 => w.div_ceil(2) * 4 * h,
            Layout::Bgr24BottomUp => (w * 3).next_multiple_of(4) * h,
            Layout::Bgrx32BottomUp => w * 4 * h,
        }
    }
}

fn clamp8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// BT.601 limited range to RGB (`y`, `u`, `v` as stored).
fn yuv_rgb(y: i32, u: i32, v: i32) -> [u8; 3] {
    let c = y - 16;
    let d = u - 128;
    let e = v - 128;
    [
        clamp8((298 * c + 409 * e + 128) >> 8),
        clamp8((298 * c - 100 * d - 208 * e + 128) >> 8),
        clamp8((298 * c + 516 * d + 128) >> 8),
    ]
}

/// BT.601 full range to RGB.
fn jfif_rgb(y: i32, u: i32, v: i32) -> [u8; 3] {
    let (c, d, e) = (256 * y + 128, u - 128, v - 128);
    [
        clamp8((c + 359 * e) >> 8),
        clamp8((c - 88 * d - 183 * e) >> 8),
        clamp8((c + 454 * d) >> 8),
    ]
}

/// `rgb` (`w × h`, RGB888) turned clockwise by `quarters` quarter turns: its size then, and its pixels. `None` when it is
/// shorter than its size says.
#[must_use]
pub fn turned(rgb: Vec<u8>, w: usize, h: usize, quarters: u32) -> Option<(usize, usize, Vec<u8>)> {
    if rgb.len() != w * h * 3 {
        return None;
    }
    let (tw, th) = if quarters % 2 == 1 { (h, w) } else { (w, h) };
    // the pixel that comes to (x, y)
    let from = |x: usize, y: usize| match quarters % 4 {
        1 => (y, h - 1 - x),
        2 => (w - 1 - x, h - 1 - y),
        _ => (w - 1 - y, x),
    };
    if quarters.is_multiple_of(4) {
        return Some((w, h, rgb));
    }
    let mut out = Vec::with_capacity(rgb.len());
    for y in 0..th {
        for x in 0..tw {
            let (fx, fy) = from(x, y);
            let p = (fy * w + fx) * 3;
            out.extend_from_slice(&rgb[p..p + 3]);
        }
    }
    Some((tw, th, out))
}

/// The shrink factor for a `w × h` picture to stay at least `want` in both directions: the largest whole `k` with
/// `w / k >= want.0` and `h / k >= want.1` (1 when the picture is smaller).
#[must_use]
pub fn factor(w: usize, h: usize, want: (usize, usize)) -> usize {
    (w / want.0.max(1)).min(h / want.1.max(1)).max(1)
}

/// `data` (`w × h` in `layout`) as RGB888, top row first, each output pixel the mean of a `k × k` block: `(w / k, h /
/// k, rgb)`. `None` when `data` is shorter than the layout says.
#[must_use]
pub fn to_rgb(layout: Layout, data: &[u8], w: usize, h: usize, k: usize) -> Option<(usize, usize, Vec<u8>)> {
    let k = k.max(1);
    if w == 0 || h == 0 || data.len() < layout.size(w, h) {
        return None;
    }
    let (ow, oh) = (w / k, h / k);
    if ow == 0 || oh == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(ow * oh * 3);
    let n = (k * k) as i32;
    for oy in 0..oh {
        for ox in 0..ow {
            let (x0, y0) = (ox * k, oy * k);
            let px = match layout {
                Layout::Nv12 | Layout::I420 | Layout::J420 | Layout::Yuy2 => {
                    let mut ys = 0i32;
                    for y in y0..y0 + k {
                        for x in x0..x0 + k {
                            ys += i32::from(luma(layout, data, w, h, x, y));
                        }
                    }
                    let (u, v) = chroma(layout, data, w, h, x0 + k / 2, y0 + k / 2);
                    let rgb = if layout == Layout::J420 { jfif_rgb } else { yuv_rgb };
                    rgb(ys / n, i32::from(u), i32::from(v))
                }
                Layout::Bgr24BottomUp | Layout::Bgrx32BottomUp => {
                    let (bpp, stride) = if layout == Layout::Bgr24BottomUp {
                        (3, (w * 3).next_multiple_of(4))
                    } else {
                        (4, w * 4)
                    };
                    let mut acc = [0i32; 3];
                    for y in y0..y0 + k {
                        let row = (h - 1 - y) * stride;
                        for x in x0..x0 + k {
                            let p = row + x * bpp;
                            acc[0] += i32::from(data[p + 2]);
                            acc[1] += i32::from(data[p + 1]);
                            acc[2] += i32::from(data[p]);
                        }
                    }
                    [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8]
                }
            };
            out.extend_from_slice(&px);
        }
    }
    Some((ow, oh, out))
}

fn luma(layout: Layout, data: &[u8], w: usize, _h: usize, x: usize, y: usize) -> u8 {
    match layout {
        Layout::Yuy2 => data[y * w.div_ceil(2) * 4 + (x / 2) * 4 + (x & 1) * 2],
        _ => data[y * w + x],
    }
}

fn chroma(layout: Layout, data: &[u8], w: usize, h: usize, x: usize, y: usize) -> (u8, u8) {
    let (x, y) = (x.min(w - 1), y.min(h - 1));
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    match layout {
        Layout::Nv12 => {
            let p = w * h + (y / 2) * cw * 2 + (x / 2) * 2;
            (data[p], data[p + 1])
        }
        Layout::I420 | Layout::J420 => {
            let p = (y / 2) * cw + x / 2;
            (data[w * h + p], data[w * h + cw * ch + p])
        }
        _ => {
            let p = y * cw * 4 + (x / 2) * 4;
            (data[p + 1], data[p + 3])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_nv12_and_yuy2_are_grey_and_limited_range_black_is_black() {
        // 4 x 2, Y 126 (mid grey in limited range), neutral chroma
        let mut nv12 = vec![126u8; 8];
        nv12.extend([128u8; 4]);
        let (w, h, rgb) = to_rgb(Layout::Nv12, &nv12, 4, 2, 1).unwrap();
        assert_eq!((w, h), (4, 2));
        assert!(rgb.iter().all(|&c| c == 128), "{rgb:?}");
        let yuy2 = [16u8, 128, 16, 128, 16, 128, 16, 128].repeat(2);
        let (_, _, rgb) = to_rgb(Layout::Yuy2, &yuy2, 4, 2, 2).unwrap();
        assert_eq!(rgb, vec![0, 0, 0, 0, 0, 0], "black, shrunk to 2 x 1");
    }

    #[test]
    fn a_dib_is_turned_right_way_up_and_to_rgb() {
        // 1 x 2 RGB24: the bottom row first in memory (blue), then the top (red); rows padded to 4 bytes
        let dib = [255u8, 0, 0, 0, 0, 0, 255, 0];
        let (_, _, rgb) = to_rgb(Layout::Bgr24BottomUp, &dib, 1, 2, 1).unwrap();
        assert_eq!(rgb, vec![255, 0, 0, 0, 0, 255], "red on top, blue below");
        assert!(to_rgb(Layout::Bgr24BottomUp, &dib[..7], 1, 2, 1).is_none());
    }

    #[test]
    fn full_range_is_read_from_black_to_white_and_in_its_colours() {
        let one = |y: u8, u: u8, v: u8| to_rgb(Layout::J420, &[y, y, y, y, u, v], 2, 2, 2).unwrap().2;
        assert_eq!(one(0, 128, 128), [0, 0, 0]);
        assert_eq!(one(255, 128, 128), [255, 255, 255]);
        // JFIF's red, green and blue
        for (yuv, rgb) in [
            ((76, 85, 255), [255, 0, 0]),
            ((150, 44, 21), [0, 255, 0]),
            ((29, 255, 107), [0, 0, 255]),
        ] {
            let got = one(yuv.0, yuv.1, yuv.2);
            assert!(got.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 3), "{got:?}, {rgb:?}");
        }
    }

    #[test]
    fn a_picture_is_turned_clockwise_by_quarters() {
        // 3 x 2: a b c over d e f, each pixel its letter three times
        let picture = |s: &str| s.bytes().flat_map(|b| [b; 3]).collect::<Vec<u8>>();
        let at = |q| turned(picture("abcdef"), 3, 2, q).unwrap();
        assert_eq!(at(0), (3, 2, picture("abcdef")));
        assert_eq!(at(1), (2, 3, picture("daebfc")));
        assert_eq!(at(2), (3, 2, picture("fedcba")));
        assert_eq!(at(3), (2, 3, picture("cfbead")));
        assert_eq!(at(5), at(1));
        assert_eq!(turned(vec![0; 17], 3, 2, 1), None);
    }

    #[test]
    fn the_factor_keeps_the_sensor_covered() {
        assert_eq!(factor(1920, 1080, (352, 288)), 3);
        assert_eq!(factor(640, 480, (352, 288)), 1);
        assert_eq!(factor(160, 120, (352, 288)), 1);
    }
}
