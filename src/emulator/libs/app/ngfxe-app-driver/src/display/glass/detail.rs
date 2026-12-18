// SPDX-License-Identifier: MPL-2.0

//! What shows in a monochrome glass from near ([`GlassDetail`]): the lines between its cells, the dark ones' shadow and
//! the reflector's grain. One model, in micrometres and in linear light, and every scale shows its averages over the
//! canvas's pixels:
//!
//! - **The cells.** A cell's body ends a clear line before the next one. A canvas pixel is ink by how much of it dark
//!   bodies cover, and glass for the rest. Under [`LINES_FROM`] canvas pixels a cell a line would only make the ink
//!   paler: the bodies are drawn to fill their cells there. A clear body shows a little too while the phone shows a
//!   picture: it keeps a small part of all the light back, so the field of cells is a little darker than the glass
//!   round it.
//! - **The light from above**, the room's and a part of the phone's own, falls through the cells on the reflector a
//!   little behind them. The dark bodies' shadow lies in it, moved and blurred, on the clear cells and on the glass
//!   round the cells alike. A dark cell hides what lies behind it.
//! - **The grain** is the reflector's: that light a little uneven, white noise blurred to the size of its spots. Each
//!   point of the noise is drawn from its place on the glass, counted from the cells' corner, so the grain is the same
//!   in every drawing and in both apps, and runs on from the cells into the glass round them.
//! - **The rest of the phone's own light** comes evenly from behind the cells: neither shows in it. The lines beside a
//!   dark body show none of it: it would draw a bright net over every dark field, and a light word in one would fade.
//!
//! A pixel covered by `c` of dark bodies and `e` of clear ones is, in each channel, `ink × c + above × (1 − shadow) ×
//! (1 + grain) × t + even × (t − l)` with `t = 1 − c − kept × e`: `above` and `even` are the ground's light in two
//! parts, `kept` is what a clear body keeps back, and `l = (1 − c − e) × c ÷ (c + e)` the lines beside dark bodies. With
//! no shadow, grain, lines and nothing kept back that is the flat painting.
//!
//! How strong all that is, a person chooses (`ngfxe_app_model::options::PhoneOptions::lcd_strength`): at 100 % by the
//! part's own values, and else so many times as wide a line, as much kept back, as strong a grain (up to
//! [`LCD_GRAIN_MAX`]) and as much light lost to the shadow, though never more than in the part's deepest. The lines
//! beside dark bodies stay in the part's own shadow: in a stronger one they would go out just as they grow wider, and
//! in a weaker one shine as they grow finer.
//!
//! The glass without a dark cell is kept as a picture: a frame is that picture, the dark cells' shadow on it, and their
//! bodies over both.

use core::f64::consts::{PI, SQRT_2};
use core::ops::Range;

use libm::{erf, sqrt};
use ngfxe_app_model::options::LCD_GRAIN_MAX;
use ngfxe_app_proto::glass::{FaceGlass, GlassDetail, encoded, linear};
use ngfxe_digest::mix::splitmix64;

use super::super::Picture;

/// The fewest canvas pixels a cell across at which the lines between the cells are drawn.
const LINES_FROM: u32 = 3;

/// Where a blur ends, in standard deviations: a seven-hundredth of it lies beyond on either side.
const REACH: f64 = 3.0;

/// The whole of the light, as a shadow's share of it is held.
const ONE: u32 = 1 << 15;

/// The glass's colours are made for so many steps of the light on its reflector, up to twice the ground's at [`GROUND`],
/// and for each of these at 0 to [`COVERS`] steps of how much of a pixel the cells cover. A colour's place among them is
/// its cover's step × [`STEPS`] + its light's.
const STEPS: u32 = 2048;
const GROUND: u32 = STEPS / 2;
const COVERS: u32 = 16;

/// The steps a light is held in to be looked up as sRGB.
const LIGHTS: u32 = 4096;

/// What a canvas row shows of the rows of cells.
#[derive(Clone, Debug)]
struct Row {
    /// The rows of cells it crosses and how much of it their bodies cover: one, or more where a cell is no whole number
    /// of canvas pixels high; none in the glass round the cells.
    bodies: Vec<(usize, f64)>,
    /// The rows of cells whose shadow falls on it, and how much of the light each takes, of 65,536.
    shadows: Vec<(usize, u32)>,
}

impl Row {
    /// How much of it bodies cover.
    fn filled(&self) -> f64 {
        self.bodies.iter().map(|b| b.1).sum()
    }
}

/// A drawing's size: the cells across and down, the canvas pixels a cell across, and those of glass round the cells.
type Size = ([usize; 2], u32, usize);

/// What the size of a drawing and its strength decide, made once for them.
#[derive(Clone, Debug)]
struct Layout {
    size: Size,
    /// How strongly what shows from near is drawn, percent of the glass's own values.
    strength: u32,
    /// Canvas pixels across and down.
    canvas: [usize; 2],
    /// How much of each canvas column of a cell its body covers.
    body: Vec<f64>,
    /// A cell's shadow across, of [`ONE`]: it begins `before` canvas pixels left of the cell.
    shadow: Vec<u32>,
    before: usize,
    /// How much of the light the deepest shadow takes by the glass's own values, of [`ONE`].
    deepest: u32,
    rows: Vec<Row>,
    /// Each canvas pixel's place among the glass's colours ([`STEPS`]) with no dark cell near.
    places: Vec<u16>,
}

/// The colours of the glass at one light of the phone's.
#[derive(Clone, Debug)]
struct Colours {
    light: u8,
    /// The ground's light in two parts: what falls through the cells, and what comes evenly from behind.
    above: [f64; 3],
    even: [f64; 3],
    ink: [f64; 3],
    /// How much of the light a clear body keeps back.
    kept: f64,
    /// A pixel all ink.
    dark: [u8; 4],
    /// A pixel without ink at each place ([`STEPS`]).
    clear: Vec<[u8; 4]>,
    /// The glass without a dark cell.
    empty: Vec<[u8; 4]>,
}

/// Paints a glass with what shows in it from near (module head). It keeps what a drawing's size, its strength and the
/// phone's light decide, for as long as they stay.
#[derive(Clone, Debug)]
pub(super) struct Detailed {
    glass: FaceGlass,
    /// The sRGB value of each of the [`LIGHTS`].
    srgb: Vec<u8>,
    layout: Option<Layout>,
    colours: Option<Colours>,
}

impl Detailed {
    /// The painter of `glass`.
    pub(super) fn new(glass: FaceGlass) -> Detailed {
        Detailed {
            glass,
            srgb: (0..=LIGHTS)
                .map(|i| encoded(f64::from(i) / f64::from(LIGHTS)))
                .collect(),
            layout: None,
            colours: None,
        }
    }

    /// How dark each cell is (0 to 255, row-major; none: the empty glass of a phone that shows no picture) into `out`,
    /// at a light of `light` percent, what shows from near `strength` percent as strong as the glass's own values have
    /// it. There is a cell at least.
    pub(super) fn paint(&mut self, dark: Option<&[u8]>, size: Size, strength: u32, light: u8, out: &mut Picture) {
        let made_for = |l: &Layout| l.size == size && l.strength == strength;
        if self.layout.take_if(|l| !made_for(l)).is_some() {
            self.colours = None;
        }
        self.colours.take_if(|c| c.light != light);
        let layout = self
            .layout
            .get_or_insert_with(|| Layout::new(&self.glass, size, strength));
        let colours = self
            .colours
            .get_or_insert_with(|| Colours::new(&self.glass, light, layout, &self.srgb));

        let across = layout.canvas[0];
        out.width = across as u32;
        out.height = layout.canvas[1] as u32;
        out.rgba.clear();
        let Some(dark) = dark else {
            // no cell is driven, and none shows
            let bare = |&at: &u16| colours.clear[usize::from(at) % STEPS as usize];
            out.rgba.extend(layout.places.iter().flat_map(bare));
            return;
        };
        out.rgba.extend_from_slice(colours.empty.as_flattened());
        let cols = size.0[0];
        let has_dark: Vec<bool> = dark.chunks_exact(cols).map(|row| row.iter().any(|&d| d > 0)).collect();
        let mut shade = Shade::new(layout);
        let mut ink = vec![0.0; cols];
        let lines = out.rgba.chunks_exact_mut(across * 4);
        for ((row, line), places) in layout.rows.iter().zip(lines).zip(layout.places.chunks_exact(across)) {
            // the shadow on the glass
            shade.fall(dark, row.shadows.iter().filter(|s| has_dark[s.0]));
            for run in shade.runs() {
                let pixels = line[run.start * 4..run.end * 4].chunks_exact_mut(4);
                for ((px, &lost), &at) in pixels.zip(&shade.lost()[run.clone()]).zip(&places[run]) {
                    px.copy_from_slice(&colours.clear[shaded(at, layout.loses(lost))]);
                }
            }
            // the bodies over it
            let down = row.filled();
            ink.fill(0.0);
            for &(r, share) in row.bodies.iter().filter(|b| has_dark[b.0]) {
                for (ink, &d) in ink.iter_mut().zip(&dark[r * cols..]) {
                    *ink += share * f64::from(d) / 255.0;
                }
            }
            for (k, ink) in ink.iter().enumerate().filter(|c| *c.1 > 0.0) {
                for (x, body) in (layout.left(k)..).zip(&layout.body) {
                    let lost = shade.lost()[x];
                    let levels = [layout.loses(lost), lost >> 16].map(|lost| level(shaded(places[x], lost)));
                    let bodies = layout.held(down * body);
                    line[x * 4..][..4].copy_from_slice(&colours.covered(ink * body, bodies, levels, &self.srgb));
                }
            }
        }
    }
}

/// The dark cells' shadow along one canvas row after another.
struct Shade<'a> {
    layout: &'a Layout,
    /// How much each column of cells takes of the light on the row, of 65,536.
    takes: Vec<u32>,
    /// How much of the light each canvas pixel loses, of 65,536 × [`ONE`], from `before` pixels left of the first one.
    lost: Vec<u32>,
    /// Where it loses any, left to right.
    runs: Vec<Range<usize>>,
}

impl<'a> Shade<'a> {
    fn new(layout: &'a Layout) -> Shade<'a> {
        Shade {
            layout,
            takes: vec![0; layout.size.0[0]],
            lost: vec![0; layout.canvas[0] + layout.shadow.len()],
            runs: Vec::new(),
        }
    }

    /// The shadow of the cells `dark` on a canvas row, on which these rows of cells take their shares of the light.
    fn fall<'r>(&mut self, dark: &[u8], rows: impl Iterator<Item = &'r (usize, u32)>) {
        for run in self.runs.drain(..) {
            self.lost[run].fill(0);
        }
        self.takes.fill(0);
        for &(r, share) in rows {
            for (takes, &d) in self.takes.iter_mut().zip(&dark[r * self.layout.size.0[0]..]) {
                *takes += share * u32::from(d) / 255;
            }
        }
        for (k, &takes) in self.takes.iter().enumerate().filter(|t| *t.1 > 0) {
            let start = self.layout.left(k);
            let run = start..start + self.layout.shadow.len();
            for (lost, share) in self.lost[run.clone()].iter_mut().zip(&self.layout.shadow) {
                *lost += takes * share;
            }
            match self.runs.last_mut() {
                Some(last) if last.end >= run.start => last.end = run.end,
                _ => self.runs.push(run),
            }
        }
    }

    /// How much of the light each canvas pixel loses.
    fn lost(&self) -> &[u32] {
        &self.lost[self.layout.before..]
    }

    /// The canvas pixels the shadow lies on.
    fn runs(&self) -> impl Iterator<Item = Range<usize>> {
        let (before, across) = (self.layout.before, self.layout.canvas[0]);
        self.runs
            .iter()
            .map(move |run| run.start.saturating_sub(before)..(run.end - before).min(across))
    }
}

impl Layout {
    fn new(glass: &FaceGlass, size: Size, strength: u32) -> Layout {
        let GlassDetail {
            line,
            shadow,
            blur,
            dark,
            grain,
            grain_light,
            ..
        } = glass.detail;
        let ([cols, rows], scale, margin) = size;
        let n = scale as usize;
        let high = glass.rows(u16::try_from(rows).unwrap_or(u16::MAX), scale) as usize;
        let canvas = [cols * n + 2 * margin, high + 2 * margin];
        // a cell in canvas pixels, and a canvas pixel in micrometres
        let cell = [n as f64, high.max(1) as f64 / rows.max(1) as f64];
        let um: [f64; 2] = core::array::from_fn(|i| f64::from(glass.pitch[i].max(1)) / cell[i]);
        let line: [f64; 2] = core::array::from_fn(|i| f64::from(line[i]) / um[i]);
        let drawn = if scale < LINES_FROM {
            [0.0; 2]
        } else {
            line.map(|line| line * times(strength))
        };
        // where a body begins and ends along an axis, with this line after it
        let ends = |at: usize, axis: usize, line: [f64; 2]| {
            let start = at as f64 * cell[axis];
            (start, start + cell[axis] - line[axis])
        };
        // the shadow's blur, a canvas pixel's own width in it
        let soft: [f64; 2] = um.map(|um| sqrt((f64::from(blur) / um) * (f64::from(blur) / um) + 1.0 / 12.0));
        let aside: [f64; 2] = core::array::from_fn(|i| f64::from(shadow[i]) / um[i]);

        let before = (REACH * soft[0] - aside[0]).max(0.0).ceil();
        let after = (cell[0] + aside[0] + REACH * soft[0]).ceil();
        let (start, end) = ends(0, 0, line);
        let across = (0..(before + after) as usize)
            .map(|i| {
                let x = i as f64 + 0.5 - before - aside[0];
                (bell(start - x, end - x, soft[0]) * f64::from(ONE)).round() as u32
            })
            .collect();
        let row = |y: usize| {
            let y = y as f64 - margin as f64;
            let bodies = (0..rows)
                .map(|r| {
                    let (start, end) = ends(r, 1, drawn);
                    (r, end.min(y + 1.0) - start.max(y))
                })
                .filter(|&(_, share)| share > 1e-6)
                .collect();
            let y = y + 0.5 - aside[1];
            let shadows = (0..rows)
                .map(|r| (r, ends(r, 1, line)))
                .filter(|&(_, (start, end))| start - y < REACH * soft[1] && y - end < REACH * soft[1])
                .map(|(r, (start, end))| {
                    let share = bell(start - y, end - y, soft[1]) * f64::from(dark.min(100)) / 100.0;
                    (r, (share * 65_536.0).round() as u32)
                })
                .collect();
            Row { bodies, shadows }
        };
        let grain_light = f64::from(grain_light) / 1000.0 * times(strength.min(LCD_GRAIN_MAX));
        let mut layout = Layout {
            size,
            strength,
            canvas,
            body: (0..n)
                .map(|i| (ends(0, 0, drawn).1 - i as f64).clamp(0.0, 1.0))
                .collect(),
            shadow: across,
            before: before as usize,
            deepest: ONE * u32::from(dark.min(100)) / 100,
            rows: (0..canvas[1]).map(row).collect(),
            places: uneven(canvas, um, margin, f64::from(grain), grain_light),
        };
        layout.cover();
        layout
    }

    /// How much of its light a canvas pixel loses to the shadow, of [`ONE`], where by the glass's own values it loses
    /// `lost` of 65,536 × [`ONE`].
    fn loses(&self, lost: u32) -> u32 {
        let own = lost >> 16;
        (own.saturating_mul(self.strength) / 100).min(own.max(self.deepest))
    }

    /// The share of a canvas pixel bodies cover, `share` of it, as the colour beside dark ones is made from it: what they
    /// leave open in [`COVERS`] steps by the glass's own values, and at another strength in steps so many times as wide,
    /// as the lines are. Half a step counts as covered, as where no dark cell is near ([`Layout::cover`]).
    fn held(&self, share: f64) -> f64 {
        let step = times(self.strength) / f64::from(COVERS);
        1.0 - ((1.0 - share) / step - 0.5).ceil() * step
    }

    /// The canvas column a column of cells begins at.
    fn left(&self, column: usize) -> usize {
        self.size.2 + column * self.body.len()
    }

    /// Moves each canvas pixel's place from the bare glass's colours to those of as many clear bodies as cover it.
    fn cover(&mut self) {
        let cells = self.left(0)..self.left(self.size.0[0]);
        for (row, places) in self.rows.iter().zip(self.places.chunks_exact_mut(self.canvas[0])) {
            let down = row.filled();
            for (at, body) in places[cells.clone()].iter_mut().zip(self.body.iter().cycle()) {
                *at += (down * body * f64::from(COVERS)).round() as u16 * STEPS as u16;
            }
        }
    }
}

impl Colours {
    /// The colours at `light` percent, and the glass of this layout with no dark cell near.
    fn new(glass: &FaceGlass, light: u8, layout: &Layout, srgb: &[u8]) -> Colours {
        let through = f64::from(glass.detail.own_light.min(100)) / 100.0;
        let room = glass.ground.map(linear);
        let own: [f64; 3] = {
            let ground = glass.ground_light(light);
            core::array::from_fn(|i| ground[i] - room[i])
        };
        let above: [f64; 3] = core::array::from_fn(|i| room[i] + through * own[i]);
        let even = own.map(|v| v * (1.0 - through));
        let ink = glass.ink_light(light);
        let [r, g, b] = ink.map(encoded);
        let kept = (f64::from(glass.detail.clear) / 1000.0 * times(layout.strength)).min(1.0);
        let clear: Vec<[u8; 4]> = (0..(COVERS + 1) * STEPS)
            .map(|at| {
                let level = level(at as usize);
                let let_by = 1.0 - kept * f64::from(at / STEPS) / f64::from(COVERS);
                let [r, g, b] = core::array::from_fn(|i| look_up(srgb, (above[i] * level + even[i]) * let_by));
                [r, g, b, u8::MAX]
            })
            .collect();
        Colours {
            light,
            above,
            even,
            ink,
            kept,
            dark: [r, g, b, u8::MAX],
            empty: layout.places.iter().map(|&at| clear[usize::from(at)]).collect(),
            clear,
        }
    }

    /// A pixel covered by `bodies`, `ink` of it by dark ones, whose reflector is at these levels of the light from above:
    /// as strongly as asked, and in the glass's own shadow.
    fn covered(&self, ink: f64, bodies: f64, [level, own]: [f64; 2], srgb: &[u8]) -> [u8; 4] {
        if ink > 0.999 {
            return self.dark;
        }
        // the rest of it is lines, as many of them beside dark bodies as these have of the bodies
        let bodies = bodies.max(ink);
        let lines = (1.0 - bodies) * ink / bodies.max(1e-6);
        let let_by = 1.0 - ink - self.kept * (bodies - ink);
        let [r, g, b] = core::array::from_fn(|i| {
            let above = self.above[i] * level * let_by + self.above[i] * (own - level) * lines;
            look_up(srgb, self.ink[i] * ink + (above + self.even[i] * (let_by - lines)))
        });
        [r, g, b, u8::MAX]
    }
}

/// What a strength multiplies the glass's own values by: at 100 % 1, which leaves each as it is.
fn times(strength: u32) -> f64 {
    f64::from(strength) / 100.0
}

/// The place among the glass's colours of a pixel at `at` whose reflector loses `lost` of its light, of [`ONE`].
fn shaded(at: u16, lost: u32) -> usize {
    let step = u32::from(at) % STEPS;
    (u32::from(at) - step + step * ONE.saturating_sub(lost) / ONE) as usize
}

/// The light from above at a place among the glass's colours: 1 at [`GROUND`].
fn level(at: usize) -> f64 {
    (at % STEPS as usize) as f64 / f64::from(GROUND)
}

/// The sRGB value of a light, 1 and more as the brightest.
fn look_up(srgb: &[u8], light: f64) -> u8 {
    srgb[((light * f64::from(LIGHTS) + 0.5) as usize).min(LIGHTS as usize)]
}

/// How much of a bell round 0, `s` its standard deviation, lies from `a` to `b`.
fn bell(a: f64, b: f64, s: f64) -> f64 {
    (erf(b / (s * SQRT_2)) - erf(a / (s * SQRT_2))) / 2.0
}

/// The light from above on a canvas of `canvas` pixels, `um` micrometres each, `margin` of them before the cells each
/// way, in its steps: [`GROUND`], made uneven by a grain of `spot` micrometres and of the standard deviation `strong`.
fn uneven(canvas: [usize; 2], um: [f64; 2], margin: usize, spot: f64, strong: f64) -> Vec<u16> {
    let [across, down] = canvas;
    if spot <= 0.0 || strong <= 0.0 {
        return vec![GROUND as u16; across * down];
    }
    // the noise's points lie near enough to one another for their spots to run together
    let step = spot * 4.0 / 3.0;
    // for each canvas pixel of an axis: the first point whose spot reaches it, and how much of that one's and of the
    // next ones' spots lies in it
    let reached = |axis: usize| -> Vec<(i32, Vec<f32>)> {
        (0..canvas[axis])
            .map(|at| {
                let start = (at as f64 - margin as f64) * um[axis];
                let end = start + um[axis];
                let first = ((start - REACH * spot) / step).ceil() as i32;
                let last = ((end + REACH * spot) / step).floor() as i32;
                let share = |p: i32| {
                    let p = f64::from(p) * step;
                    bell(start - p, end - p, spot) as f32
                };
                (first, (first..=last).map(share).collect())
            })
            .collect()
    };
    let (columns, rows) = (reached(0), reached(1));
    let ends = |of: &[(i32, Vec<f32>)]| {
        let first = of.first().map_or(0, |p| p.0);
        (first, of.last().map_or(first, |p| p.0 + p.1.len() as i32))
    };
    let ((left, right), (top, bottom)) = (ends(&columns), ends(&rows));
    // the noise's rows, each averaged along the canvas
    let mut lines = Vec::with_capacity((bottom - top) as usize * across);
    for row in top..bottom {
        let noise: Vec<f32> = (left..right).map(|column| noise(column, row)).collect();
        lines.extend(columns.iter().map(|(first, shares)| -> f32 {
            let points = &noise[(first - left) as usize..];
            points.iter().zip(shares).map(|(p, share)| p * share).sum()
        }));
    }
    // as strong as asked at a point: the spots' light a step from one another, over the pixel
    let strong = (strong * 2.0 * spot * sqrt(PI) * step / (um[0] * um[1]) * f64::from(GROUND)) as f32;
    let mut light = Vec::with_capacity(across * down);
    let mut sum = vec![0.0_f32; across];
    for (first, shares) in &rows {
        sum.fill(0.0);
        let lines = lines[(first - top) as usize * across..].chunks_exact(across);
        for (line, share) in lines.zip(shares) {
            for (s, v) in sum.iter_mut().zip(line) {
                *s += v * share;
            }
        }
        let bright = (STEPS - 1) as f32;
        light.extend(
            sum.iter()
                .map(|s| (GROUND as f32 + s * strong).round().min(bright) as u16),
        );
    }
    light
}

/// The noise at a point of the glass: evenly spread about 0, its standard deviation 1.
fn noise(column: i32, row: i32) -> f32 {
    let place = u64::from(row as u32) << 32 | u64::from(column as u32);
    let even = (splitmix64(place) >> 40) as f32 / (1 << 23) as f32 - 1.0; // −1 to 1
    even * 1.732_050_8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{MAX_SCALE, glass::Painter};
    use ngfxe_app_model::options::{LCD_STRENGTH, LCD_STRENGTH_MAX, LCD_STRENGTH_MIN, LCD_STRENGTH_STEP};

    /// Cells of 0.32 × 0.42 mm, with all that shows from near.
    const GLASS: FaceGlass = FaceGlass {
        pitch: [320, 420],
        round: [1300, 1900, 800, 500],
        ground: [155, 167, 156],
        ink: [41, 47, 47],
        ground_lit: [217, 225, 244],
        ink_lit: [42, 40, 74],
        detail: GlassDetail {
            line: [12, 12],
            shadow: [75, 140],
            blur: 100,
            dark: 75,
            own_light: 40,
            clear: 60,
            grain: 30,
            grain_light: 53,
        },
    };

    /// Small letters as a phone writes them, a bar along the right edge and one along the bottom: `#` a dark cell.
    const WORDS: [&str; 16] = [
        "........................",
        ".#...#.................#",
        ".##.##..##..###..#..#..#",
        ".#.#.#.#..#.#..#.#..#..#",
        ".#...#.####.#..#.#..#..#",
        ".#...#.#....#..#.#..#..#",
        ".#...#..###.#..#..###..#",
        ".......................#",
        ".#..#.........#......#.#",
        ".##.#..###.##.#..##..#.#",
        ".#.##.#..#.#.##.#..#.#.#",
        ".#..#.#..#.#..#.####.#.#",
        ".#..#..###.#..#.#......#",
        ".................###.#.#",
        "........................",
        "########################",
    ];
    const SIZE: [u16; 2] = [24, 16];

    /// The phone's picture of `cells`, `#` dark.
    fn picture(cells: &[&str]) -> Vec<u8> {
        let cell = |c: char| [if c == '#' { 0 } else { u8::MAX }; 3];
        cells.iter().flat_map(|row| row.chars().flat_map(cell)).collect()
    }

    /// `rgb` with its dark cells clear and its clear ones dark.
    fn negative(rgb: &[u8]) -> Vec<u8> {
        rgb.iter().map(|v| u8::MAX - v).collect()
    }

    fn painted(glass: FaceGlass, rgb: Option<&[u8]>, scale: u32, margin: u32, light: u8) -> Picture {
        strong(LCD_STRENGTH, glass, rgb, scale, margin, light)
    }

    /// The same, what shows from near `strength` percent as strong as the glass's own.
    fn strong(strength: u32, glass: FaceGlass, rgb: Option<&[u8]>, scale: u32, margin: u32, light: u8) -> Picture {
        let mut p = Picture::default();
        let mut painter = Painter::new(glass);
        if strength != LCD_STRENGTH {
            painter.strength(strength);
        }
        assert!(painter.paint_detailed(rgb, SIZE, scale, margin, light, &mut p));
        p
    }

    fn flat(glass: FaceGlass, rgb: Option<&[u8]>, scale: u32, margin: u32, light: u8) -> Picture {
        let mut p = Picture::default();
        assert!(Painter::new(glass).paint(rgb, SIZE, scale, margin, light, &mut p));
        p
    }

    /// The light of the pixels `of` names, its mean and its standard deviation.
    fn light(p: &Picture, of: impl Fn(u32, u32) -> bool) -> (f64, f64) {
        let lights: Vec<f64> = (0..p.height)
            .flat_map(|y| (0..p.width).map(move |x| (x, y)))
            .filter(|&(x, y)| of(x, y))
            .map(|(x, y)| linear(p.rgba[((y * p.width + x) * 4 + 1) as usize]))
            .collect();
        let count = lights.len() as f64;
        let mean = lights.iter().sum::<f64>() / count;
        let spread = lights.iter().map(|l| (l - mean) * (l - mean)).sum::<f64>() / count;
        (mean, spread.sqrt())
    }

    /// With nothing to show from near, the cells are the flat painting's to a rounding.
    #[test]
    fn nothing_from_near_is_the_flat_painting() {
        let glass = FaceGlass {
            detail: GlassDetail::default(),
            ..GLASS
        };
        let words = picture(&WORDS);
        for scale in 1..=MAX_SCALE {
            for (margin, light) in [(0, 0), (5, 37), (9, 100)] {
                for rgb in [Some(&words[..]), None] {
                    let (a, b) = (
                        painted(glass, rgb, scale, margin, light),
                        flat(glass, rgb, scale, margin, light),
                    );
                    assert_eq!((a.width, a.height), (b.width, b.height));
                    let most = a.rgba.iter().zip(&b.rgba).map(|(a, b)| a.abs_diff(*b)).max();
                    assert!(most <= Some(2), "scale {scale}, light {light}: {most:?}");
                }
            }
        }
    }

    /// The same picture has the same bytes every time, and those of the pinned digest on each host that runs this test:
    /// by the glass's own values, a quarter as strong and twice as strong.
    #[test]
    fn a_drawing_is_the_same_every_time() {
        let words = picture(&WORDS);
        let pinned = [
            (100, 0x67a9_ca59_e90f_3986),
            (25, 0x44c3_dcd3_32d5_404e),
            (200, 0xdd29_cbaa_34de_f316),
        ];
        let drawn = pinned.map(|(strength, _)| {
            let mut painter = Painter::new(GLASS);
            painter.strength(strength);
            let mut p = Picture::default();
            let mut all = Vec::new();
            for scale in (1..=MAX_SCALE).rev() {
                for light in [0, 60, 100] {
                    assert!(painter.paint_detailed(Some(&words), SIZE, scale, 2 * scale, light, &mut p));
                    assert_eq!(
                        p,
                        strong(strength, GLASS, Some(&words), scale, 2 * scale, light),
                        "scale {scale}, {strength} %"
                    );
                    all.extend_from_slice(&p.rgba);
                }
            }
            (strength, ngfxe_digest::fnv::fnv1a64_of(&all))
        });
        assert_eq!(drawn, pinned, "the pinned pictures: {drawn:#x?}");
    }

    /// A painter that keeps what it can draws as a new one does, whichever alone has changed since its last picture: the
    /// size, the margin, the cells, the light, the strength, or whether the phone shows a picture at all.
    #[test]
    fn a_change_leaves_nothing_of_the_last_drawing() {
        let words = picture(&WORDS);
        let bar = negative(&words);
        let (words, bar) = (Some(&words[..]), Some(&bar[..]));
        let mut painter = Painter::new(GLASS);
        let mut p = Picture::default();
        for (step, (rgb, scale, margin, light, strength)) in [
            (words, 4, 3, 100, 100),
            (words, 5, 3, 100, 100),
            (words, 3, 3, 100, 100),
            (words, 3, 3, 100, 200),
            (words, 3, 3, 100, 25),
            (words, 3, 8, 100, 25),
            (bar, 3, 8, 100, 25),
            (bar, 3, 8, 45, 25),
            (bar, 3, 8, 45, 100),
            (None, 3, 8, 45, 100),
            (None, 3, 8, 45, 150),
            (None, 2, 8, 45, 150),
            (None, 2, 0, 45, 150),
            (bar, 2, 0, 45, 150),
            (words, 8, 0, 45, 150),
            (words, 8, 0, 45, 100),
            (None, 8, 0, 0, 100),
            (words, 8, 0, 0, 100),
        ]
        .into_iter()
        .enumerate()
        {
            painter.strength(strength);
            assert!(painter.paint_detailed(rgb, SIZE, scale, margin, light, &mut p));
            assert_eq!(p, strong(strength, GLASS, rgb, scale, margin, light), "step {step}");
        }
    }

    /// The steps of the strength, weakest first.
    fn steps() -> impl Iterator<Item = u32> {
        (LCD_STRENGTH_MIN..=LCD_STRENGTH_MAX).step_by(LCD_STRENGTH_STEP as usize)
    }

    /// By the glass's own values a pixel beside dark bodies has the cover it has beside clear ones, half a step and all.
    #[test]
    fn a_dark_cell_changes_no_cover_by_the_own_values() {
        let [own, weak] = [100, 25].map(|strength| Layout::new(&GLASS, ([24, 16], 4, 0), strength));
        for share in (0..=4 * COVERS).map(|i| f64::from(i) / f64::from(4 * COVERS)) {
            let clear = (share * f64::from(COVERS)).round() / f64::from(COVERS);
            assert!((own.held(share) - clear).abs() < 1e-12, "{share}");
            assert!(
                (weak.held(share) - share).abs() < 1e-12,
                "{share}: a quarter as wide a step"
            );
        }
    }

    /// Each step of the strength makes the shadow deeper, the grid clearer in a dark field and the field of cells
    /// darker, lit and unlit, and none of them much more than the others; the grain grows with them up to its most and
    /// stays.
    #[test]
    fn every_part_follows_the_strength() {
        let smooth = FaceGlass {
            detail: GlassDetail {
                grain_light: 0,
                ..GLASS.detail
            },
            ..GLASS
        };
        // a stem one cell wide, and nothing but dark cells
        let stem = ["............#..........."; 16];
        let (stem, dark, clear) = (picture(&stem), [0; 24 * 16 * 3], [u8::MAX; 24 * 16 * 3]);
        // a share of the light at each step: each more than the last, and none by a third of the whole way
        let even = |what: &str, shares: &[f64]| {
            let third = (shares[shares.len() - 1] - shares[0]) / 3.0;
            let grows = |w: &[f64]| w[0] < w[1] && w[1] < w[0] + third;
            assert!(shares.windows(2).all(grows), "{what}: {shares:?}");
        };
        for scale in 2..=MAX_SCALE {
            for at in [0, 100] {
                let of =
                    |p: &Picture, x: Range<u32>, y: Range<u32>| light(p, |a, b| x.contains(&a) && y.contains(&b)).0;
                let middle = |p: &Picture| p.height / 4..p.height * 3 / 4;
                let beside = |strength: u32| {
                    let p = strong(strength, smooth, Some(&stem), scale, 0, at);
                    1.0 - of(&p, 13 * scale..14 * scale, middle(&p)) / of(&p, scale..4 * scale, middle(&p))
                };
                even(
                    &format!("the shadow, scale {scale}, light {at}"),
                    &steps().map(beside).collect::<Vec<_>>(),
                );
                let field = |strength: u32| {
                    let p = strong(strength, smooth, Some(&clear), scale, scale, at);
                    1.0 - of(&p, scale..p.width - scale, scale..p.height - scale) / of(&p, 0..p.width, 0..1)
                };
                even(
                    &format!("the field, scale {scale}, light {at}"),
                    &steps().map(field).collect::<Vec<_>>(),
                );
                if scale >= LINES_FROM {
                    let lines = |strength: u32| {
                        let p = strong(strength, smooth, Some(&dark), scale, 0, at);
                        let cells = 6 * scale..18 * scale;
                        let bright = light(&p, |x, y| {
                            cells.contains(&x) && x % scale == scale - 1 && middle(&p).contains(&y)
                        });
                        bright.0 - linear(if at == 0 { GLASS.ink } else { GLASS.ink_lit }[1])
                    };
                    even(
                        &format!("the grid, scale {scale}, light {at}"),
                        &steps().map(lines).collect::<Vec<_>>(),
                    );
                }
            }
            let grain = |strength: u32| {
                let (mean, spread) = light(&strong(strength, GLASS, None, scale, 0, 0), |_, _| true);
                // less what whole 8-bit levels add to it: an even spread over one of them
                let level = encoded(mean);
                let [all, rounding] = [spread / mean, (linear(level + 1) / linear(level) - 1.0) / sqrt(12.0)];
                sqrt(all * all - rounding * rounding)
            };
            let own = grain(LCD_STRENGTH);
            for strength in steps() {
                let (grain, want) = (grain(strength), own * times(strength.min(LCD_GRAIN_MAX)));
                assert!(
                    (grain / want - 1.0).abs() < 0.1,
                    "the grain, scale {scale}, {strength} %: {grain}, wanted {want}"
                );
            }
        }
    }

    /// However strong it is asked, the shadow nowhere takes more of the light than it does by the glass's own values
    /// under a wide dark field.
    #[test]
    fn a_stronger_shadow_is_never_darker_than_the_deepest() {
        let smooth = FaceGlass {
            detail: GlassDetail {
                line: [0, 0],
                clear: 0,
                grain_light: 0,
                ..GLASS.detail
            },
            ..GLASS
        };
        // the glass below a wide dark field
        let mut field = [u8::MAX; 24 * 16 * 3];
        field[..24 * 12 * 3].fill(0);
        for scale in 1..=MAX_SCALE {
            let shade = |strength: u32| {
                let p = strong(strength, smooth, Some(&field), scale, 0, 0);
                let (below, middle) = (p.height * 12 / 16, p.width / 2);
                let at = |y: u32| linear(p.rgba[((y * p.width + middle) * 4 + 1) as usize]);
                (below + 1..p.height).map(at).fold(f64::MAX, f64::min) / linear(GLASS.ground[1])
            };
            let deepest = 1.0 - f64::from(GLASS.detail.dark) / 100.0;
            assert!(
                shade(LCD_STRENGTH_MAX) > deepest - 0.01,
                "scale {scale}: {} of {deepest}",
                shade(LCD_STRENGTH_MAX)
            );
        }
    }

    /// The glass goes on round the cells: its grain is the same whatever the margin, no line runs along the cells'
    /// edge, and the last column's and the last row's shadow fall on it.
    #[test]
    fn the_margin_has_no_seam() {
        let words = picture(&WORDS);
        for scale in 1..=MAX_SCALE {
            for rgb in [Some(&words[..]), None] {
                let (near, far) = (
                    painted(GLASS, rgb, scale, 3, 0),
                    painted(GLASS, rgb, scale, 3 + 4 * scale, 0),
                );
                for y in 0..near.height {
                    let at = |p: &Picture, skip: u32| ((y + skip) * p.width + skip) as usize * 4;
                    let (a, b) = (at(&near, 0), at(&far, 4 * scale));
                    let wide = near.width as usize * 4;
                    assert_eq!(near.rgba[a..a + wide], far.rgba[b..b + wide], "scale {scale}, row {y}");
                }
            }
            let margin = 4 * scale;
            let (full, empty) = (
                painted(GLASS, Some(&words), scale, margin, 0),
                painted(GLASS, None, scale, margin, 0),
            );
            // the empty glass's light changes over the cells' edge as it does elsewhere
            let step = |x: u32| {
                let of = |x: u32| (0..empty.height).map(move |y| ((y * empty.width + x) * 4 + 1) as usize);
                let steps = of(x - 1)
                    .zip(of(x))
                    .map(|(a, b)| f64::from(empty.rgba[a].abs_diff(empty.rgba[b])));
                steps.sum::<f64>() / f64::from(empty.height)
            };
            let usual = (1..empty.width).map(step).sum::<f64>() / f64::from(empty.width - 1);
            for edge in [margin, empty.width - margin] {
                assert!(step(edge) < 1.5 * usual, "scale {scale}: {} of {usual}", step(edge));
            }
            // a cell's width beyond the last column, and below the last row, beside the same of the empty glass
            let (right, bottom) = (full.width - margin, full.height - margin);
            let beside = |x: u32, y: u32| (right..right + scale).contains(&x) && (margin..bottom).contains(&y);
            let below = |x: u32, y: u32| (bottom..bottom + scale).contains(&y) && (margin..right).contains(&x);
            for (what, full, empty) in [
                ("beside", light(&full, beside).0, light(&empty, beside).0),
                ("below", light(&full, below).0, light(&empty, below).0),
            ] {
                assert!(full < 0.9 * empty, "scale {scale}, {what}: {full} of {empty}");
            }
        }
    }

    /// As the phone's light comes on, every pixel changes in small steps, and the glass round the cells only grows
    /// brighter.
    #[test]
    fn the_light_comes_on_without_a_jump() {
        let words = picture(&WORDS);
        for scale in [2, 3, 8] {
            let mut before = painted(GLASS, Some(&words), scale, scale, 0);
            for light in 1..=100 {
                let now = painted(GLASS, Some(&words), scale, scale, light);
                let most = now.rgba.iter().zip(&before.rgba).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(most <= Some(3), "scale {scale}, light {light}: {most:?}");
                // the first rows, beyond every shadow's reach
                let round = |p: &Picture| p.rgba[..p.width as usize * 4].to_vec();
                assert!(
                    round(&now).iter().zip(&round(&before)).all(|(a, b)| a >= b),
                    "scale {scale}, light {light}"
                );
                before = now;
            }
        }
    }

    /// Small letters stay as dark against the glass as they are flat, within a tenth, lit and unlit, at every scale, and
    /// within a fifth at the most strength.
    #[test]
    fn letters_stay_as_dark_as_flat() {
        let words = picture(&WORDS);
        let is_dark = |scale: u32, high: u32| {
            let words = &words;
            move |x: u32, y: u32| words[((y * 16 / high * 24 + x / scale) * 3) as usize] == 0
        };
        for scale in 1..=MAX_SCALE {
            for at in [0, 100] {
                let contrast = |p: &Picture| {
                    let dark = is_dark(scale, p.height);
                    1.0 - light(p, dark).0 / light(p, |x, y| !dark(x, y)).0
                };
                let flat = contrast(&flat(GLASS, Some(&words), scale, 0, at));
                for (strength, least) in [(LCD_STRENGTH_MIN, 0.9), (LCD_STRENGTH, 0.9), (LCD_STRENGTH_MAX, 0.8)] {
                    let near = contrast(&strong(strength, GLASS, Some(&words), scale, 0, at));
                    assert!(
                        near > least * flat,
                        "scale {scale}, light {at}, {strength} %: {near} of {flat}"
                    );
                }
            }
        }
    }

    /// A light word on a dark bar stands out from it with the phone's light on nearly as it does by the room's: of the
    /// flat painting's contrast each keeps about as much.
    #[test]
    fn a_dark_bar_stays_dark_in_the_phones_own_light() {
        let words = picture(&WORDS);
        let bar = negative(&words);
        for scale in 3..=MAX_SCALE {
            let kept = |at: u8| {
                let contrast = |p: &Picture| {
                    let dark = |x: u32, y: u32| bar[((y * 16 / p.height * 24 + x / scale) * 3) as usize] == 0;
                    (light(p, |x, y| !dark(x, y)).0 + 0.05) / (light(p, dark).0 + 0.05)
                };
                contrast(&painted(GLASS, Some(&bar), scale, 0, at)) / contrast(&flat(GLASS, Some(&bar), scale, 0, at))
            };
            let (unlit, lit) = (kept(0), kept(100));
            assert!(lit > 0.96 * unlit, "scale {scale}: {lit} of {unlit}");
        }
    }

    /// Where a cell is three canvas pixels wide and more, its last column and row let the glass through; the rest of a
    /// dark cell, and all of it where it is smaller, is plain ink.
    #[test]
    fn lines_show_from_three_pixels_a_cell() {
        let dark = [0; 24 * 16 * 3];
        for scale in [3, 6, 1, 2] {
            let p = painted(GLASS, Some(&dark), scale, 0, 0);
            let high = p.height / 16;
            let line = |x: u32, y: u32| scale >= 3 && (x % scale == scale - 1 || y % high == high - 1);
            for y in 0..p.height {
                for x in 0..p.width {
                    let at = ((y * p.width + x) * 4) as usize;
                    let ink = p.rgba[at..at + 3] == GLASS.ink;
                    assert_eq!(ink, !line(x, y), "scale {scale} at {x}, {y}");
                }
            }
        }
    }

    /// The grain leaves the glass its colour and is slight: a few hundredths of the light, less where the pixels are
    /// larger than its spots, and less again in the phone's own light.
    #[test]
    fn the_grain_is_slight() {
        // no cell keeps light back: the grain alone
        let detail = GlassDetail {
            clear: 0,
            ..GLASS.detail
        };
        let glass = FaceGlass { detail, ..GLASS };
        let mut finer = 0.0;
        for scale in 1..=MAX_SCALE {
            let of = |at: u8| {
                let (mean, spread) = light(&painted(glass, None, scale, 0, 0), |_, _| true);
                let (lit, lit_spread) = light(&painted(glass, Some(&[u8::MAX; 24 * 16 * 3]), scale, 0, at), |_, _| {
                    true
                });
                [mean, spread / mean, lit, lit_spread / lit]
            };
            let [mean, unlit, bright, lit] = of(100);
            let off = |mean: f64, colour: u8| (mean / linear(colour) - 1.0).abs();
            assert!(
                off(mean, GLASS.ground[1]) < 0.01 && off(bright, GLASS.ground_lit[1]) < 0.01,
                "scale {scale}"
            );
            assert!((0.01..0.055).contains(&unlit), "scale {scale}: {unlit}");
            assert!((0.6..0.85).contains(&(lit / unlit)), "scale {scale}: {lit} of {unlit}");
            assert!(unlit > finer * 0.97, "scale {scale}: {unlit} after {finer}");
            finer = unlit;
        }
    }

    /// While the phone shows a picture its clear cells are a little darker than the glass round them, lit as unlit, and
    /// evenly so: no row is darker than a clear cell, nor lighter than a line between two. While it is off none shows.
    #[test]
    fn the_cells_show_a_little_in_the_glass() {
        let detail = GlassDetail {
            grain_light: 0,
            ..GLASS.detail
        };
        let glass = FaceGlass { detail, ..GLASS };
        let clear = [u8::MAX; 24 * 16 * 3];
        for scale in 1..=MAX_SCALE {
            let margin = 2 * scale;
            for (rgb, at, kept) in [
                (Some(&clear[..]), 0, 0.06),
                (Some(&clear[..]), 100, 0.06),
                (None, 0, 0.0),
            ] {
                let p = painted(glass, rgb, scale, margin, at);
                let of = |x: u32, y: u32| linear(p.rgba[((y * p.width + x) * 4 + 1) as usize]);
                for y in margin..p.height - margin {
                    let row = (margin..p.width - margin).map(|x| of(x, y)).sum::<f64>() / f64::from(24 * scale);
                    let less = 1.0 - row / of(0, y);
                    assert!(
                        (0.6 * kept - 0.01..kept + 0.01).contains(&less),
                        "scale {scale}, light {at}, row {y}: {less} of {kept}"
                    );
                }
            }
        }
    }
}
