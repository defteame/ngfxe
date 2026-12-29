// SPDX-License-Identifier: MPL-2.0

//! The built-in test card as a phone's display shows it: its eight bars found on the rows of a picture, whatever their
//! size and place there. The camera trials' eye.

/// A run of a colour shorter than this many pixels along a row is no bar \[S\]: a bar is about 20 wide.
const BAR_MIN: usize = 4;

/// The test card's bars, left to right: each colour's channels high (`true`) or low.
pub const BARS: [[bool; 3]; 8] = [
    [true, true, true],
    [true, true, false],
    [false, true, true],
    [false, true, false],
    [true, false, true],
    [true, false, false],
    [false, false, true],
    [false, false, false],
];

/// A channel's level read as high or low, `None` between \[S\].
const fn level(v: u8) -> Option<bool> {
    if v >= 160 {
        Some(true)
    } else if v < 96 {
        Some(false)
    } else {
        None
    }
}

/// Ends a run of colour `cur`, `len` pixels long: a bar where it is long enough and not the bar before it again.
fn close_run(cur: Option<[bool; 3]>, len: usize, runs: &mut Vec<[bool; 3]>) {
    if let Some(c) = cur
        && len >= BAR_MIN
        && runs.last() != Some(&c)
    {
        runs.push(c);
    }
}

/// Row `y` of the `width`-wide RGB picture `rgb`: its runs of one colour at least [`BAR_MIN`] long, the same colour's
/// runs joined.
fn runs_on_row(rgb: &[u8], width: usize, y: usize) -> Vec<[bool; 3]> {
    let row = &rgb[y * width * 3..(y + 1) * width * 3];
    let mut runs: Vec<[bool; 3]> = Vec::new();
    let (mut cur, mut len) = (None, 0usize);
    for px in row.chunks_exact(3) {
        let c = match (level(px[0]), level(px[1]), level(px[2])) {
            (Some(r), Some(g), Some(b)) => Some([r, g, b]),
            _ => None,
        };
        if c == cur {
            len += 1;
        } else {
            close_run(cur, len, &mut runs);
            (cur, len) = (c, 1);
        }
    }
    close_run(cur, len, &mut runs);
    runs
}

/// Whether row `y` crosses the eight bars in order.
#[must_use]
pub fn bars_on_row(rgb: &[u8], width: usize, y: usize) -> bool {
    runs_on_row(rgb, width, y).windows(BARS.len()).any(|w| w == BARS)
}

/// The card's bars that row `y` crosses in order, the middle two (green, magenta) among them, and none beside: how
/// many. The panel's own colours at both ends don't count.
#[must_use]
pub fn middle_bars_on_row(rgb: &[u8], width: usize, y: usize) -> Option<usize> {
    let runs = runs_on_row(rgb, width, y);
    let green = runs.windows(2).position(|w| w == &BARS[3..5])?;
    let before = (0..=green.min(3))
        .take_while(|i| runs[green - i] == BARS[3 - i])
        .count();
    let after = (0..4)
        .take_while(|i| runs.get(green + 1 + i) == Some(&BARS[4 + i]))
        .count();
    Some(before + after)
}
