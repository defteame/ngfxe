// SPDX-License-Identifier: MPL-2.0

//! The 7610's (WD2, `RH-51`) camera: its viewfinder shows what the module sees, and a picture taken shows it still.
//! Needs `--features wd2` and the first build's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build
//! rh51-v4.0421.4` makes it): a loud skip without it.
//!
//! The die its build pins, started again as a session runs it, no cell on the air, the DSP's own code running (LLE
//! mode), the power key pressed as the factory's procedure presses it, the module seeing the built-in test card. S60's
//! two questions at its first start (the time, the date) answered with OK, then from the idle screen Camera, its left
//! soft key; after [`OPEN`], the joystick's press takes a picture. The trial holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - pictures came in at the camera port while Camera stood open;
//! - the viewfinder: the test card's eight bars in order (white, yellow, cyan, green, magenta, red, blue, black) on
//!   over [`BAR_ROWS`] rows of the panel, and the picture moving (the card's square crosses it);
//! - the picture taken: the bars on over [`BAR_ROWS`] rows, and the picture still.
//!
//! It prints the counts and the rows, never a pixel. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::Frontend;
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::BUILD;
use ngfxe_tests::{fail, read_image};

/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// S60's first question, the time, stands by then \[C:run: the first build's die, its OK there answered\].
const TIME_ASKED: u64 = 700_000_000;
/// From the first OK to the second question's OK, the date \[C:run: "Date: 01/01/2004" stands from about 745 M\].
const DATE_AFTER: u64 = 100_000_000;
/// From the second OK to the idle screen, and a little more \[C:run: the idle screen from about 820 M\].
const IDLE_AFTER: u64 = 40_000_000;
/// From Camera's key to its viewfinder, and more \[C:run: the empty slot's note, then the viewfinder 140 M steps after
/// the key\].
const OPEN: u64 = 200_000_000;
/// From the joystick's press to the picture taken standing on the screen \[C:run: about 110 M steps\].
const TAKEN: u64 = 200_000_000;
/// Rows of the panel the bars must cross, in order, for the card to count as shown \[S\]: the viewfinder's bars cross
/// about 77 of the panel's 208 rows, the picture's about 80.
const BAR_ROWS: usize = 30;
/// A run of a colour shorter than this many pixels along a row is no bar \[S\]: a bar is about 20 wide.
const BAR_MIN: usize = 4;

/// The test card's bars, left to right: each colour's channels high (`true`) or low.
const BARS: [[bool; 3]; 8] = [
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

/// Whether row `y` of the `width`-wide RGB picture `rgb` crosses the eight bars in order: its runs of one colour at
/// least [`BAR_MIN`] long, the same colour's runs joined, hold them one after another.
fn bars_on_row(rgb: &[u8], width: usize, y: usize) -> bool {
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
    runs.windows(BARS.len()).any(|w| w == BARS)
}

/// The phone in a session.
struct Phone {
    f: Frontend,
}

impl Phone {
    /// The session on the die, the module seeing the built-in test card (no `--camera`).
    fn open(test: &str, die: Vec<u8>) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
        // no cell on the air, as the factory's runs
        o.net.cell.on = false;
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            ..SessionInputs::default()
        };
        let s = Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))?;
        let mut p = Phone {
            f: Frontend::new(test, s),
        };
        p.f.drain();
        Ok(p)
    }

    /// Runs to step `to`.
    fn run_to(&mut self, to: u64) -> Result<(), Failed> {
        while self.f.s.steps() < to {
            let n = (to - self.f.s.steps()).min(SLICE);
            let stop = self.f.s.run(GuestDuration::Steps(n));
            self.f.drain();
            match stop {
                RunStop::Budget => {}
                other => {
                    return Err(fail(format!(
                        "the session stopped at step {}: {other:?}",
                        self.f.s.steps()
                    )));
                }
            }
        }
        Ok(())
    }

    /// Presses `name` for [`HOLD`] steps, then runs `after` steps more.
    fn press(&mut self, name: &str, after: u64) -> Result<(), Failed> {
        let key = self.f.key(name);
        self.f.s.command(Command::Key { key, down: true });
        self.f.drain();
        let to = self.f.s.steps() + HOLD;
        self.run_to(to)?;
        self.f.s.command(Command::Key { key, down: false });
        self.f.drain();
        let to = self.f.s.steps() + after;
        self.run_to(to)
    }

    /// The panel's picture: its width and its RGB bytes.
    fn picture(&self) -> Result<(usize, Vec<u8>), Failed> {
        let frames = self.f.s.frames();
        let f = frames.first().ok_or_else(|| fail("the session has no frame"))?;
        Ok((usize::from(f.width), f.rgb.to_vec()))
    }

    /// The panel's rows that cross the bars in order.
    fn bar_rows(&self) -> Result<Vec<usize>, Failed> {
        let (width, rgb) = self.picture()?;
        let height = rgb.len() / (width * 3).max(1);
        Ok((0..height).filter(|&y| bars_on_row(&rgb, width, y)).collect())
    }

    /// The pictures that came in at the camera port so far.
    fn pictures(&self) -> u64 {
        match self.f.s.assembled().machine.nodes().first() {
            Some(AnyNode::Wd2(n)) => n.fab().d.ccp.n_frames,
            _ => 0,
        }
    }
}

/// The rows as `first..last (n)`, for the lines.
fn rows(r: &[usize]) -> String {
    match (r.first(), r.last()) {
        (Some(a), Some(b)) => format!("{a}..{b} ({})", r.len()),
        _ => String::from("none"),
    }
}

/// The camera (the module's text).
fn camera(c: &mut Checks) -> Result<(), Failed> {
    let die = read_image(BUILD)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(BUILD)
        .ok_or_else(|| fail("the first build is not registered"))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let t0 = std::time::Instant::now();
    let mut p = Phone::open("camera", die)?;
    p.run_to(TIME_ASKED)?;
    p.press("lsk", DATE_AFTER)?;
    p.press("lsk", IDLE_AFTER)?;
    let before = p.pictures();
    p.press("lsk", OPEN)?;
    let finder_at = p.f.s.steps();
    let finder = p.bar_rows()?;
    let (_, a) = p.picture()?;
    p.run_to(finder_at + SECOND / 2)?;
    let (_, b) = p.picture()?;
    let came = p.pictures() - before;
    p.press("select", TAKEN)?;
    let taken_at = p.f.s.steps();
    let taken = p.bar_rows()?;
    let (_, still) = p.picture()?;
    p.run_to(taken_at + SECOND)?;
    let (_, later) = p.picture()?;
    say(&format!(
        "wd2_camera {BUILD}: {came} picture(s) came in at the camera port while Camera stood open; the viewfinder's \
         bars at {} on rows {}, half a second later the picture {}; the picture taken at {} on rows {}, a second \
         later {}; {:.0} s of host time",
        secs(finder_at),
        rows(&finder),
        if a == b { "the same" } else { "moved" },
        secs(taken_at),
        rows(&taken),
        if still == later { "the same" } else { "moved" },
        t0.elapsed().as_secs_f64()
    ));
    c.ok(&format!("pictures came in at the camera port ({came})"), came > 0)?;
    c.ok(
        &format!("the viewfinder shows the test card's bars in order on over {BAR_ROWS} rows"),
        finder.len() > BAR_ROWS,
    )?;
    c.ok("the viewfinder's picture moves", a != b)?;
    c.ok(
        &format!("the picture taken shows the bars in order on over {BAR_ROWS} rows"),
        taken.len() > BAR_ROWS,
    )?;
    c.ok("the picture taken stands still", still == later)?;
    Ok(())
}

fn main() {
    let name = "wd2: the camera -- the viewfinder shows the module's picture, and one taken stands";
    trial::run(vec![trial::on_die(name, BUILD, false, camera)]);
}
