// SPDX-License-Identifier: MPL-2.0

//! The camera's card: the camera model's own test card at the sensor's size, dimmed, with a few words in large letters,
//! which the phone's camera sees while the app asks the host for its camera or the host refuses it ("CAMERA" / "WAITING
//! FOR" / "PERMISSION"). The page names the words (`camera_card`); here they are drawn the same on every host: this
//! project's own 5 × 7 capital font, each letter pixel a square of the largest size that fits the longest line in nine
//! tenths of the sensor's width and all lines in two thirds of its height, centred on a dark band, the first line amber
//! and the rest white, so the phone's viewfinder (the sensor scaled to about a fifth) shows letters seven to ten screen
//! pixels high. The card goes to the session as a live camera frame (`Command::CameraFrame`), and the replay log keeps
//! it as what the camera saw.

use font::{Glyph, glyph};

/// Pixels a letter is wide and high, in the font's own units, and the gaps after a letter and below a line.
const W: u32 = 5;
const H: u32 = 7;
const GAP_X: u32 = 1;
const GAP_Y: u32 = 3;

/// The card's lines, at most.
pub(super) const MAX_LINES: usize = 4;
/// A line's letters, at most.
pub(super) const MAX_CHARS: usize = 20;

/// The card at `width × height` as RGBA (a camera frame's layout) with `lines` on it (letters drawn as capitals,
/// characters the font lacks as spaces), at most [`MAX_LINES`] lines of [`MAX_CHARS`] each.
#[must_use]
pub(super) fn card(width: u16, height: u16, lines: &[String]) -> Vec<u8> {
    let (w, h) = (u32::from(width), u32::from(height));
    let rgb = ngfxe_emu_session::live::test_card(width, height);
    // the test card dimmed to a third: the words are what is read
    let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
    for p in rgb.chunks_exact(3) {
        out.extend_from_slice(&[p[0] / 3, p[1] / 3, p[2] / 3, 255]);
    }
    let lines: Vec<Vec<Glyph>> = lines
        .iter()
        .take(MAX_LINES)
        .map(|l| l.chars().take(MAX_CHARS).map(glyph).collect())
        .collect();
    let longest = lines.iter().map(Vec::len).max().unwrap_or(0) as u32;
    if longest == 0 || w == 0 || h == 0 {
        return out;
    }
    let n = lines.len() as u32;
    // the letters' scale: the longest line in 9/10 of the width, the lines in 2/3 of the height
    let line_w = longest * (W + GAP_X) - GAP_X;
    let block_h = n * (H + GAP_Y) - GAP_Y;
    let s = (w * 9 / 10 / line_w).min(h * 2 / 3 / block_h).max(1);
    // the band behind the words: a margin of two letter-pixels about them, across the whole width
    let top = (h.saturating_sub(block_h * s)) / 2;
    let band = (top.saturating_sub(2 * s), (top + block_h * s + 2 * s).min(h));
    for y in band.0..band.1 {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            for c in &mut out[i..i + 3] {
                *c /= 4;
            }
        }
    }
    for (k, line) in lines.iter().enumerate() {
        let len = line.len() as u32;
        if len == 0 {
            continue;
        }
        let lw = (len * (W + GAP_X) - GAP_X) * s;
        let x0 = (w.saturating_sub(lw)) / 2;
        let y0 = top + k as u32 * (H + GAP_Y) * s;
        let colour: [u8; 3] = if k == 0 { [255, 196, 64] } else { [255, 255, 255] };
        for (j, g) in line.iter().enumerate() {
            let gx = x0 + j as u32 * (W + GAP_X) * s;
            for (row, bits) in g.iter().enumerate() {
                for col in 0..W {
                    if bits & (1 << (W - 1 - col)) == 0 {
                        continue;
                    }
                    for dy in 0..s {
                        let y = y0 + row as u32 * s + dy;
                        if y >= h {
                            continue;
                        }
                        for dx in 0..s {
                            let x = gx + col * s + dx;
                            if x >= w {
                                continue;
                            }
                            let i = ((y * w + x) * 4) as usize;
                            out[i..i + 3].copy_from_slice(&colour);
                        }
                    }
                }
            }
        }
    }
    out
}

/// The font: a letter's seven rows, each five bits, the leftmost the highest.
mod font {
    /// A letter's rows.
    pub(super) type Glyph = [u8; 7];

    /// `c`'s letter: capitals, digits and a few marks; a small letter drawn as its capital; anything else a space.
    pub(super) fn glyph(c: char) -> Glyph {
        match c.to_ascii_uppercase() {
            'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
            'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
            'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
            'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
            'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
            'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
            'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
            'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
            'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
            'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
            'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
            'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
            'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
            'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
            'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
            'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
            'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
            'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
            'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
            'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
            'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
            'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
            'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
            'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
            'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
            'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
            '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
            '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
            '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
            '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
            '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
            '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
            '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
            '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
            '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
            '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
            '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
            ',' => [0x00, 0x00, 0x00, 0x00, 0x0C, 0x04, 0x08],
            ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
            '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
            '\'' | '\u{2019}' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
            '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
            '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
            '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
            '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
            ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
            _ => [0; 7],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(w: &[&str]) -> Vec<String> {
        w.iter().map(|s| (*s).to_owned()).collect()
    }

    /// Pixels of the card that are a letter's colour.
    fn lettered(px: &[u8]) -> (usize, usize) {
        let mut amber = 0;
        let mut white = 0;
        for p in px.chunks_exact(4) {
            match [p[0], p[1], p[2]] {
                [255, 196, 64] => amber += 1,
                [255, 255, 255] => white += 1,
                _ => {}
            }
        }
        (amber, white)
    }

    #[test]
    fn the_words_are_drawn_large_and_centred_on_the_dimmed_card() {
        // the 6220's CIF sensor and the 3220's VGA one
        for (w, h) in [(352u16, 288u16), (640, 480)] {
            let c = card(w, h, &words(&["Camera", "waiting for", "permission"]));
            assert_eq!(c.len(), usize::from(w) * usize::from(h) * 4);
            let (amber, white) = lettered(&c);
            assert!(amber > 200 && white > 600, "{w}x{h}: {amber} amber, {white} white");
            // the longest line, 11 letters, fills most of the width: a letter-pixel 4 at CIF, 8 at VGA
            let s = (u32::from(w) * 9 / 10 / 65).min(u32::from(h) * 2 / 3 / 27);
            assert_eq!(s, if w == 352 { 4 } else { 8 });
            // left and right halves hold about as many white pixels (centred)
            let half = |right: bool| {
                c.chunks_exact(4)
                    .enumerate()
                    .filter(|(i, p)| ((i % usize::from(w)) >= usize::from(w) / 2) == right && p[..3] == [255, 255, 255])
                    .count()
            };
            let (l, r) = (half(false), half(true));
            assert!(l.abs_diff(r) * 5 < l.max(r), "{l} left, {r} right");
            // the card away from the words is the test card dimmed: no pixel brighter than a third
            let corner = &c[..4];
            assert!(corner[..3].iter().all(|&v| v <= 85), "{corner:?}");
        }
    }

    #[test]
    fn other_words_draw_another_card_and_none_the_dimmed_test_card() {
        let a = card(352, 288, &words(&["CAMERA", "WAITING FOR", "PERMISSION"]));
        let b = card(352, 288, &words(&["CAMERA BLOCKED", "ALLOW IT IN", "SITE SETTINGS"]));
        assert_ne!(a, b);
        assert_eq!(
            a,
            card(352, 288, &words(&["camera", "waiting for", "permission"])),
            "capitals either way"
        );
        let none = card(352, 288, &[]);
        assert_eq!(lettered(&none), (0, 0));
        let test = ngfxe_emu_session::live::test_card(352, 288);
        assert_eq!(none[..4], [test[0] / 3, test[1] / 3, test[2] / 3, 255]);
        // too many lines and too long a line: cut, never a panic
        let long = card(
            64,
            48,
            &words(&["A VERY LONG LINE INDEED OF WORDS", "2", "3", "4", "5"]),
        );
        assert_eq!(long.len(), 64 * 48 * 4);
    }
}
