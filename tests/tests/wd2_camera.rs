// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' camera (the 7610's and the 6600's, [`PHONES`]): the viewfinder shows what the module sees, and a
//! picture taken shows it still. Needs `--features wd2` and each one's die in the die cache (`NGFXE_CACHE`; `ngfxe
//! factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The die its build pins, started again as a session runs it, no cell on the air, the DSP's own code running (LLE
//! mode), the power key pressed as the factory's procedure presses it, the module seeing the built-in test card. S60's
//! two questions at its first start (the time, the date) answered with OK, then from the idle screen Camera, its left
//! soft key; once the viewfinder shows the card, the joystick's press takes a picture. Each key waits for the screen it
//! is meant for, never for a count of steps: a view S60 has not drawn whole drops keys. The trial holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - the camera is in use, as the app's page is told, while the viewfinder stands and never before Camera opens: the
//!   7610's own software takes pictures at each start, and no page may ask for a camera then;
//! - pictures came in at the camera port while Camera stood open;
//! - the viewfinder: the test card's eight bars in order (white, yellow, cyan, green, magenta, red, blue, black) on
//!   over [`BAR_ROWS`] rows of the panel, and the picture moving (the card's square crosses it);
//! - the picture taken: the bars on over [`BAR_ROWS`] rows, and the picture still.
//!
//! A second trial of each phone tries what Camera sets at the module. The joystick up: the viewfinder shows the card's
//! middle bars alone, larger, and the picture taken shows as many. With an even dark picture before the lens, night
//! mode (the 7610's menu entry, the 6600's third tab): the viewfinder is brighter, and so is the picture taken.
//!
//! It prints the counts and the rows, never a pixel. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::FrameFormat;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::{Frontend, steady};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::phone::panel_took_all;
use ngfxe_tests::wd2::{ASKED_SHA256, PHONES};
use ngfxe_tests::{fail, read_image};

/// Steps a slice runs at most before the trial looks at the session's events.
const SLICE: u64 = 4_000_000;
/// How long a key is held: `ngfxe run --keys`' default.
const HOLD: u64 = 3_000_000;
/// Steps between the walk's looks at the screen while it waits for one.
const LOOK: u64 = 1_000_000;
/// How long a screen stands unchanged before the walk takes it as drawn.
const STILL: u64 = SECOND / 2;
/// How long the idle screen stands before Camera's key: S60 draws a view in parts, and a key before it stands is lost.
const DRAWN: u64 = 2 * SECOND;
/// How long the walk waits for S60's first question from the start \[C:run: it stands by 580 M steps\].
const ASKED_BY: u64 = 60 * SECOND;
/// How long the walk waits for a key's answer on the screen \[C:run: the viewfinder about 170 M steps after Camera's
/// key, the empty slot's note first; the picture taken's view about 100 M steps after the joystick's press\].
const DRAWN_BY: u64 = 10 * SECOND;
/// The panel's rows above the picture in the picture taken's view: the title pane and the navigation pane.
const TOP_ROWS: usize = 48;
/// The picture taken's view above the picture on each of [`PHONES`], as the RGB888 SHA-256 of the frame's first
/// [`TOP_ROWS`] rows. After the joystick's press the 7610's viewfinder stands still for about 2.4 s, then the view says
/// "Saving image" for about 1.5 s, then "Image", its navigation pane empty \[C:run: the first build's die under the WD2
/// node's behaviour 31\]. The 6600's says "Saving image" within half a second and for about 2.5 s, then "Image" in its
/// navigation pane \[C:run: `nhl10-v5.53.0`'s under 35\].
const TAKEN_TOP: [&str; 2] = [
    "e81e1d2ffdc07e7b86fb7cbea56d68bdb2fe82eae8a0f67cb69b42924c6162f9",
    "2108fcc555a624b487a6bc7233a49964827eababf8ad59fcde9cabeecb37f067",
];
/// Rows of the panel the bars must cross, in order, for the card to count as shown \[S\]: the viewfinder's bars cross
/// about 77 of the panel's 208 rows, the picture's about 80; on the 6600 the picture's 60.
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

/// The value of the dark picture put before the lens for night mode.
const DARK: u8 = 40;
/// How much brighter night mode has to make it, in quarters \[C: both modules' longer exposure takes three or four
/// pictures' times; S: four times the light is twice the value\].
const BRIGHTER: u32 = 6;
/// The rows and columns of the panel that hold nothing but the picture, in the viewfinder and in the picture taken's
/// view, on both phones \[C:run\].
const MIDDLE: [std::ops::Range<usize>; 2] = [80..120, 60..110];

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
fn bars_on_row(rgb: &[u8], width: usize, y: usize) -> bool {
    runs_on_row(rgb, width, y).windows(BARS.len()).any(|w| w == BARS)
}

/// The card's bars that row `y` crosses in order, the middle two (green, magenta) among them, and none beside: how
/// many. The panel's own colours at both ends don't count.
fn middle_bars_on_row(rgb: &[u8], width: usize, y: usize) -> Option<usize> {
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

/// The phone in a session.
struct Phone {
    f: Frontend,
    /// The use of its camera as the app's driver reads it.
    uses: ngfxe_app_driver::driver::Uses,
    /// Whether the camera is in use now, and the steps at which that changed.
    in_use: bool,
    changes: Vec<u64>,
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
            uses: ngfxe_app_driver::driver::Uses::new(),
            in_use: false,
            changes: Vec::new(),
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
            let (us, live) = (self.f.s.status().guest_us, self.f.s.live_status());
            let (camera, _) = self.uses.look(us, &live);
            if camera != self.in_use {
                self.in_use = camera;
                self.changes.push(self.f.s.steps());
            }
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
        steady(&self.f.s)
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

    /// Runs until the screen is `pin` and has stood [`STILL`] steps, for at most `within` steps from now.
    fn until_screen(&mut self, what: &str, pin: &str, within: u64) -> Result<(), Failed> {
        self.until(what, within, |_, now, still| Ok(now == pin && still >= STILL))
    }

    /// Runs [`LOOK`] steps at a time until `drawn` holds for the phone, its screen and the steps the screen has stood
    /// unchanged, for at most `within` steps from now: `what` names the screen awaited.
    fn until(
        &mut self,
        what: &str,
        within: u64,
        drawn: impl Fn(&Phone, &str, u64) -> Result<bool, Failed>,
    ) -> Result<(), Failed> {
        let by = self.f.s.steps() + within;
        let (mut seen, mut since) = (self.screen(), self.f.s.steps());
        loop {
            let now = self.screen();
            if now != seen {
                (seen, since) = (now, self.f.s.steps());
            }
            if drawn(self, &seen, self.f.s.steps() - since)? {
                return Ok(());
            }
            if self.f.s.steps() >= by {
                return Err(fail(format!(
                    "by step {by} the screen is not {what}: its sha256 is {seen}"
                )));
            }
            self.run_to((self.f.s.steps() + LOOK).min(by))?;
        }
    }

    /// The screen: the RGB888 SHA-256 of the session's frame.
    fn screen(&self) -> String {
        self.f
            .s
            .frames()
            .first()
            .map_or_else(String::new, |f| sha256_hex(f.rgb).to_string())
    }

    /// The RGB888 SHA-256 of the frame's first [`TOP_ROWS`] rows.
    fn top(&self) -> String {
        self.f.s.frames().first().map_or_else(String::new, |f| {
            let n = (usize::from(f.width) * 3 * TOP_ROWS).min(f.rgb.len());
            sha256_hex(&f.rgb[..n]).to_string()
        })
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

    /// The most of the card's bars about its middle that [`BAR_ROWS`] rows and more cross.
    fn middle_bars(&self) -> Result<usize, Failed> {
        let (width, rgb) = self.picture()?;
        let height = rgb.len() / (width * 3).max(1);
        let mut rows = [0usize; 9];
        for n in (0..height).filter_map(|y| middle_bars_on_row(&rgb, width, y)) {
            rows[n] += 1;
        }
        Ok((0..rows.len()).rev().find(|&n| rows[n] > BAR_ROWS).unwrap_or(0))
    }

    /// The mean value of [`MIDDLE`].
    fn middle_value(&self) -> Result<u32, Failed> {
        let (width, rgb) = self.picture()?;
        let [rows, columns] = MIDDLE;
        let (mut sum, mut n) = (0u32, 0u32);
        for y in rows {
            for v in &rgb[(y * width + columns.start) * 3..(y * width + columns.end) * 3] {
                sum += u32::from(*v);
                n += 1;
            }
        }
        Ok(sum / n.max(1))
    }

    /// Puts an even picture of `value` before the lens, as a frame of the host's camera.
    fn show_even(&mut self, value: u8) {
        self.f.s.command(Command::CameraFrame {
            width: 64,
            height: 48,
            format: FrameFormat::Rgb888,
            data: vec![value; 64 * 48 * 3],
        });
        self.f.drain();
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

/// The die `build` pins.
fn pinned(c: &mut Checks, build: &str) -> Result<Vec<u8>, Failed> {
    let die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build} is not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    Ok(die)
}

/// Answers S60's two questions and waits for the idle screen.
fn to_idle(p: &mut Phone, at: usize) -> Result<(), Failed> {
    for (question, asked) in ["the time", "the date"].into_iter().zip(ASKED_SHA256[at]) {
        p.until_screen(&format!("S60's question for {question}"), asked, ASKED_BY)?;
        p.press("lsk", 0)?;
    }
    let date = ASKED_SHA256[at][1];
    p.until("the idle screen", DRAWN_BY, |_, now, still| {
        Ok(now != date && still >= DRAWN)
    })
}

/// The zoom and night mode (the module's text).
fn settings(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (build, phone) = PHONES[at];
    let mut p = Phone::open("camera settings", pinned(c, build)?)?;
    to_idle(&mut p, at)?;
    p.press("lsk", 0)?;
    p.until("Camera's viewfinder with the card's eight bars", DRAWN_BY, |p, _, _| {
        Ok(p.middle_bars()? == BARS.len())
    })?;
    // past the empty slot's note, which eats a key
    p.run_to(p.f.s.steps() + 7 * SECOND)?;
    p.press("up", SECOND)?;
    let finder = p.middle_bars()?;
    p.press("select", 0)?;
    p.until("the picture taken's view", DRAWN_BY, |p, _, still| {
        Ok(p.top() == TAKEN_TOP[at] && still >= STILL)
    })?;
    let taken = p.middle_bars()?;
    say(&format!(
        "wd2_camera {build}: zoomed in, the viewfinder shows {finder} bar(s), the picture taken {taken}"
    ));
    c.ok(
        "zoomed in, the viewfinder shows the card's middle alone",
        (2..8).contains(&finder),
    )?;
    c.eq("the picture taken shows the same part", taken, finder)?;

    p.press("rsk", 2 * SECOND)?;
    p.press("down", SECOND)?;
    p.show_even(DARK);
    p.run_to(p.f.s.steps() + SECOND)?;
    let usual = p.middle_value()?;
    if phone.contains("7610") {
        for key in ["lsk", "down", "down", "select"] {
            p.press(key, SECOND)?;
        }
    } else {
        p.press("right", 2 * SECOND)?;
        p.press("right", 2 * SECOND)?;
    }
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    let night = p.middle_value()?;
    let top = p.top();
    p.press("select", 0)?;
    p.until("the picture taken's view", DRAWN_BY, |p, _, still| {
        Ok(p.top() != top && still >= 3 * SECOND)
    })?;
    let taken = p.middle_value()?;
    say(&format!(
        "wd2_camera {build}: a picture of {DARK} is {usual} in the viewfinder, {night} at night, {taken} taken"
    ));
    c.ok(
        "the dark picture stands in the viewfinder",
        usual.abs_diff(u32::from(DARK)) <= 12,
    )?;
    c.ok("night mode brightens the viewfinder", 4 * night >= BRIGHTER * usual)?;
    c.ok("night mode brightens the picture taken", 4 * taken >= BRIGHTER * usual)
}

/// The camera (the module's text).
fn camera(c: &mut Checks, at: usize) -> Result<(), Failed> {
    let (build, _) = PHONES[at];
    let die = pinned(c, build)?;
    let t0 = std::time::Instant::now();
    let mut p = Phone::open("camera", die)?;
    to_idle(&mut p, at)?;
    let (before, early) = (p.pictures(), p.changes.clone());
    p.press("lsk", 0)?;
    p.until(
        &format!("Camera's viewfinder, the card's bars on over {BAR_ROWS} rows"),
        DRAWN_BY,
        |p, _, _| Ok(p.bar_rows()?.len() > BAR_ROWS),
    )?;
    let finder_at = p.f.s.steps();
    let finder = p.bar_rows()?;
    let (_, a) = p.picture()?;
    p.run_to(finder_at + SECOND / 2)?;
    let (_, b) = p.picture()?;
    let came = p.pictures() - before;
    let in_use = p.in_use;
    p.press("select", 0)?;
    p.until("the picture taken's view", DRAWN_BY, |p, _, still| {
        Ok(p.top() == TAKEN_TOP[at] && still >= STILL)
    })?;
    let taken_at = p.f.s.steps();
    let taken = p.bar_rows()?;
    let (_, still) = p.picture()?;
    p.run_to(taken_at + SECOND)?;
    let (_, later) = p.picture()?;
    say(&format!(
        "wd2_camera {build}: {before} picture(s) came in at the camera port before Camera opened and {came} while it \
         stood open; the viewfinder's bars at {} on rows {}, half a second later the picture {}; the picture taken at \
         {} on rows {}, a second later {}; {:.0} s of host time",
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
        &format!("the camera isn't in use before Camera opens (changes at steps {early:?})"),
        early.is_empty(),
    )?;
    c.ok("the camera is in use while the viewfinder stands", in_use)?;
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
    panel_took_all(c, &p.f.s)
}

/// A trial's body, of the phone at that place in [`PHONES`].
type Body = fn(&mut Checks, usize) -> Result<(), Failed>;

fn main() {
    let what: [(&str, Body); 2] = [
        (
            "the viewfinder shows the module's picture, and one taken stands",
            camera,
        ),
        (
            "zoomed in and in night mode, the viewfinder and a picture taken follow",
            settings,
        ),
    ];
    let phones = PHONES.into_iter().enumerate();
    let trials = phones.flat_map(|(at, (build, phone))| {
        what.map(|(what, body)| {
            trial::on_die(
                &format!("wd2: the {phone}'s camera -- {what}"),
                build,
                false,
                move |c| body(c, at),
            )
        })
    });
    trial::run(trials.collect());
}
