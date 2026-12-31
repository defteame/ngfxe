// SPDX-License-Identifier: MPL-2.0

//! The cameras of the 9500 and the 7710: the viewfinder shows what the module sees, and a photo and a clip are kept by
//! the phone and shown again by its own programs. Needs `--features upp-omap1` and each phone's die in the die cache
//! (`NGFXE_CACHE`; `ngfxe factory build ra2-v4.55.01 rm12-v02300` makes them): a loud skip of the phone without it.
//!
//! Each phone goes on from its desk ([`omap1::from_desk`]), the module seeing the built-in test card. The 9500's Camera
//! is on its cover, so its lid is closed for it and opened to look at what it kept; the 7710's is on its desk. Each step
//! waits for the page it is meant for, known by the names of its keys. A trial holds, in this order:
//!
//! - the viewfinder: the test card's eight bars in order, the picture moving (the card's square crosses it), and the
//!   camera in use as the app's page is told, which it isn't before;
//! - the photo: the bars, and the picture still;
//! - the photo found in *Images*: the bars in its small picture, and larger as it is opened;
//! - a clip recorded with a tone at the microphone, found by *RealPlayer* and played: the bars, the picture moving for
//!   [`PLAYED`], and the tone heard, by the measure of the voice recorder's trials
//!   ([`sound`](ngfxe_tests::omap1::sound)); saved in the midst of it, the phone goes on from the save as it does itself
//!   ([`saves`](ngfxe_tests::omap1::saves)).
//!
//! It prints the counts and the rows, never a pixel. No firmware byte is kept.

use std::ops::Range;

use ngfxe_app_driver::driver::Uses;
use ngfxe_emu_proto::common::DisplayId;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::omap1::saves::go_on;
use ngfxe_tests::omap1::sound::{DICTATING, Ear, PLAYED, PLAYED_BLOCKS, Voice};
use ngfxe_tests::omap1::{self, COVER, Drawn, HOLD, MAIN, Part, RA2, RM12};
use ngfxe_tests::phone::{LOOK, Phone};
use ngfxe_tests::session::steady;
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::test_card::bars_on_row;

/// How long a picture stands unchanged before the walk takes it as no moving one: the viewfinder brings another each
/// 67 ms.
const STANDS: u64 = SECOND;
/// How long the clip is recorded: more than is played of it, as the player's first and last pictures stand \[S\].
const RECORDED: u64 = 8 * SECOND;
/// How long a step may take to its page: a program's first start on a phone as the factory leaves it takes up to 26 s
/// \[C:run\].
const OPENS: u64 = 40 * SECOND;

/// What display `on` shows now.
struct Seen {
    /// Its RGB888 pixels.
    rgb: Vec<u8>,
    /// Its rows that cross the card's bars in order.
    bars: usize,
}

/// Looks at display `on` of `p`.
fn look(p: &Phone, on: DisplayId) -> Seen {
    let frames = p.f.s.frames();
    let Some(f) = frames.iter().find(|f| f.display == on) else {
        return Seen {
            rgb: Vec::new(),
            bars: 0,
        };
    };
    let bars = (0..usize::from(f.height)).filter(|&y| bars_on_row(f.rgb, usize::from(f.width), y));
    Seen {
        rgb: f.rgb.to_vec(),
        bars: bars.count(),
    }
}

/// Runs until display `on` shows `what`: the bars on `least` rows or more, in a picture that moves within `STANDS` or
/// stands so long. Gives the rows.
fn until_bars(p: &mut Phone, what: &str, on: DisplayId, least: usize, moves: bool) -> Result<usize, Failed> {
    let (mut last, mut stood, mut most) = (Vec::new(), 0, 0);
    let came = p.until(what, OPENS, |p| {
        let now = look(p, on);
        let same = now.rgb == last;
        stood = if same { stood + LOOK } else { 0 };
        // the first look has no picture before it
        let moved = !same && !last.is_empty();
        last = now.rgb;
        most = now.bars;
        most >= least && if moves { moved } else { stood >= STANDS }
    });
    came.map_err(|e| {
        let e = e.message().unwrap_or_default();
        fail(format!("{e}; display {} has the bars on {most} rows", on.0))
    })?;
    Ok(most)
}

/// The names of a phone's keys or commands under or beside a page, which tell the page: no clock, sign or cursor of the
/// phone's is in them.
const fn page(display: DisplayId, columns: Range<usize>, rows: Range<usize>, sha256: &'static str) -> Drawn {
    let part = Part { display, columns, rows };
    Drawn { part, sha256 }
}

/// The names of the 9500's keys under its cover's display \[C:run\].
const fn under(sha256: &'static str) -> Drawn {
    page(COVER, 0..130, 114..130, sha256)
}

/// A page of the 9500's cover that has no clock, whole \[C:run\].
const fn whole(sha256: &'static str) -> Drawn {
    page(COVER, 0..130, 0..130, sha256)
}

/// The names of the 9500's keys beside its main display \[C:run\].
const fn beside(sha256: &'static str) -> Drawn {
    page(MAIN, 556..640, 0..200, sha256)
}

/// The names of the three commands beside a program's page on the 7710 \[C:run\].
const fn commands(sha256: &'static str) -> Drawn {
    page(MAIN, 520..640, 50..270, sha256)
}

/// A step of a phone's.
#[derive(Clone, Copy)]
enum Do {
    /// A key.
    Key(&'static str),
    /// The pen, at a place.
    Tap(u16, u16),
    /// The lid opened or closed.
    Lid(bool),
}

impl Do {
    fn to(self, p: &mut Phone) -> Result<(), Failed> {
        match self {
            Do::Key(name) => p.press(name, HOLD),
            Do::Tap(x, y) => p.tap(x, y),
            Do::Lid(open) => {
                p.lid(open);
                Ok(())
            }
        }
    }
}

/// Does `step` on `p`, and waits until the page `what` has come.
fn turns(p: &mut Phone, step: Do, what: &str, shows: &Drawn) -> Result<(), Failed> {
    step.to(p)?;
    p.until_shown(what, OPENS, shows)
}

/// Holds that the viewfinder on `on` shows the card on `least` rows, that it moves and that the camera is in use then,
/// as it was not `before` Camera was opened.
fn finder(c: &mut Checks, p: &mut Phone, on: DisplayId, least: usize, before: bool) -> Result<usize, Failed> {
    let rows = until_bars(p, "the viewfinder with the card's bars, moving", on, least, true)?;
    let mut uses = Uses::new();
    p.until("the camera in use", 5 * SECOND, |p| in_use(p, &mut uses))?;
    c.ok(
        "the camera is in use while the viewfinder stands, and not before",
        !before,
    )?;
    Ok(rows)
}

/// Whether the camera of `p` is in use now, as the app's page is told.
fn in_use(p: &Phone, uses: &mut Uses) -> bool {
    uses.look(p.f.s.status().guest_us, &p.f.s.live_status()).0
}

/// Whether the camera of `p` is in use at any look of two seconds.
fn used(p: &mut Phone) -> Result<bool, Failed> {
    let (mut uses, mut used) = (Uses::new(), false);
    for _ in 0..40 {
        used |= in_use(p, &mut uses);
        p.on(LOOK)?;
    }
    Ok(used)
}

/// Records for [`RECORDED`], the tone at the microphone.
fn records(p: &mut Phone) -> Result<(), Failed> {
    let (mut voice, mut ear) = (Voice::new(p, DICTATING), Ear::new(p));
    voice.speaks(p, &mut ear, RECORDED)
}

/// Holds that the clip on display [`MAIN`] goes on from a save of `build`'s phone, and that it plays from then on: the
/// bars on `least` rows, another picture in each half second of [`PLAYED`], and the tone in more than [`PLAYED_BLOCKS`]
/// of its blocks of 10 ms.
fn plays(c: &mut Checks, p: &mut Phone, build: &str, least: usize) -> Result<usize, Failed> {
    let rows = until_bars(p, "the clip in RealPlayer, moving", MAIN, least, true)?;
    go_on(c, p, build, "that plays its film", &omap1::morning())?;
    let mut ear = Ear::new(p);
    let (mut moved, turns) = (0, PLAYED / (SECOND / 2));
    for _ in 0..turns {
        let before = look(p, MAIN).rgb;
        ear.listens(p, SECOND / 2)?;
        let now = look(p, MAIN);
        moved += u64::from(now.rgb != before && now.bars >= least);
    }
    let (toned, strongest) = ear.toned();
    say(&format!(
        "{}: played: the picture moved in {moved} of {turns} half seconds, {toned} block(s) of 10 ms with the tone, the \
         strongest {strongest:.0}",
        p.f.test
    ));
    c.eq(
        "half seconds in which the clip's picture moved as it was played",
        moved,
        turns,
    )?;
    c.ok(
        &format!("the clip plays the microphone's tone back, over {PLAYED_BLOCKS} blocks ({toned})"),
        toned > PLAYED_BLOCKS,
    )?;
    Ok(rows)
}

/// The 9500 (the module's text).
fn on_the_cover(c: &mut Checks) -> Result<(), Failed> {
    const IDLE: Drawn = under("6e3be3b01f94dea8e72c06fcf83fcf373676be6aa3a76ec36c26afbd09740817");
    const CAPTURE: Drawn = under("9425b1e24ccccb0776181a9f00a0dfc4d4582dffebbf282da4009533c54e3189");
    // under a photo just taken and under a clip: Options, Delete and Back
    const KEPT: Drawn = under("15896612c0c7a8a244206bc49538eee0bf59475eefd70aa4f8d677099f3cbc8a");
    const TO_IMAGES: Drawn = whole("1b333cfe6c1d6f6b18ed7c3df508bc3b8b358f3444303cb4b2a49ca370064358");
    const OPEN_COVER: Drawn = whole("34eb7b032ab1c050337fbd8054999ac22c7a36441827d3fbc622c4e1c032f50c");
    const IMAGES: Drawn = beside("6003bb1e4a7e2560d76dd71e4acdbc2733490e80b825759946f2c4eca7a75825");
    const IMAGE: Drawn = beside("df42128f5e9c8437bbb4f0466707eb262e325ac116177a024b560f1e44798b91");
    const OPTIONS: Drawn = whole("6626c3c429d8aff4635e6a5dc19a6cc929851a3e28caa63b88311cfcbdab57ab");
    const MODES: Drawn = whole("d43ce6a5c3874cb2f8d038f33b05495dd9e0258574ecff0eb70b9d97fa235a35");
    const VIDEO: Drawn = whole("366d637981893be0f39dd4853e9c4ebb9e6459a4da04893f63a95a9e93b5327f");
    const RECORD: Drawn = under("0d3b46229c01f191ce8b3f0fa45af1c6003331af2a8f088f9c80490da40537c3");
    const RECORDS: Drawn = under("e1906404618b7c4deb98767a4fd42b7e74fc1f73450aa9cc66268108cdc5b1e8");
    const TO_PLAYER: Drawn = whole("43ca91eca78b2e05d0901c519cfd3c9f9db9fee54ce535db77e70be03600da52");
    const CLIPS: Drawn = beside("a407ffd55325fa980bd02d6b5557589592864a44d5d2aa42dfb91e403df59c09");
    let mut p = omap1::from_desk("omap1_camera: the 9500", RA2, omap1::morning())?;
    let t0 = std::time::Instant::now();
    p.lid(false);
    let before = used(&mut p)?;
    turns(&mut p, Do::Key("up"), "Camera on the cover", &CAPTURE)?;
    let seen = finder(c, &mut p, COVER, 30, before)?;
    turns(&mut p, Do::Key("select"), "the photo's page", &KEPT)?;
    let taken = until_bars(&mut p, "the photo", COVER, 30, false)?;
    turns(&mut p, Do::Key("lsk"), "the photo's options", &TO_IMAGES)?;
    turns(&mut p, Do::Key("select"), "the word to open the cover", &OPEN_COVER)?;
    turns(&mut p, Do::Lid(true), "Images", &IMAGES)?;
    let small = until_bars(&mut p, "the photo among the Images", MAIN, 20, false)?;
    turns(&mut p, Do::Key("cba1"), "the photo's page in Images", &IMAGE)?;
    let opened = until_bars(&mut p, "the photo opened", MAIN, small + 20, false)?;
    turns(&mut p, Do::Key("cba4"), "Images again", &IMAGES)?;
    turns(&mut p, Do::Lid(false), "the cover's idle display", &IDLE)?;
    turns(&mut p, Do::Key("up"), "Camera again", &CAPTURE)?;
    turns(&mut p, Do::Key("lsk"), "Camera's options", &OPTIONS)?;
    turns(&mut p, Do::Key("select"), "its modes", &MODES)?;
    turns(&mut p, Do::Key("up"), "the last of them, Video", &VIDEO)?;
    turns(&mut p, Do::Key("select"), "Record", &RECORD)?;
    until_bars(&mut p, "the viewfinder for a clip", COVER, 30, true)?;
    turns(&mut p, Do::Key("select"), "Pause and Stop", &RECORDS)?;
    records(&mut p)?;
    turns(&mut p, Do::Key("rsk"), "the clip's page", &KEPT)?;
    turns(&mut p, Do::Key("lsk"), "the clip's options", &TO_PLAYER)?;
    turns(
        &mut p,
        Do::Key("select"),
        "the word to open the cover again",
        &OPEN_COVER,
    )?;
    turns(&mut p, Do::Lid(true), "RealPlayer", &CLIPS)?;
    Do::Key("cba1").to(&mut p)?;
    let played = plays(c, &mut p, RA2, 40)?;
    over(c, &p, "9500", [seen, taken, small, opened, played], t0)
}

/// The 7710 (the module's text).
fn on_the_desk(c: &mut Checks) -> Result<(), Failed> {
    const CHOSEN: Drawn = commands("34a3e4c9343729dead680dab0d4a8a08a706e012b60ad7b7da8e5b00d665b598");
    const CAPTURE: Drawn = commands("e05bd272cda0e1582cfda211385cf13c801258914f5645de55b902ac49630222");
    const SAVE: Drawn = commands("49906f725c26e9fe0978847326fd4407c60ec97258980cb0ff7467a5dbbe65e8");
    const IMAGES: Drawn = commands("b24cd464439f9c7ac9f33c376100645cb2a753dfa18da32b0e666b80c0464f21");
    const IMAGE: Drawn = commands("2086108fa76ccb51f4ef0cf304d3316cfe51865b3684f3430c58d6260115f257");
    const RECORD: Drawn = commands("4e1e8afddf9a94c644afb73e626f03c4c7c133b66af3a05c7517cdb2ecf24f3e");
    const RECORDS: Drawn = commands("da9c55ff40d723fa1295fdc810a0803f9c3a0b927acdc5579e3b74024f6836b9");
    const CLIPS: Drawn = commands("e33d6c486b90a2f581168952fe45000f93da22efad066e0e12dbe7ed19d67eff");
    // the three commands beside a program's page, from the top
    const TOP: Do = Do::Tap(565, 85);
    const MIDDLE: Do = Do::Tap(565, 166);
    const LOWEST: Do = Do::Tap(565, 247);
    let mut p = omap1::from_desk("omap1_camera: the 7710", RM12, omap1::morning())?;
    let t0 = std::time::Instant::now();
    let before = used(&mut p)?;
    turns(&mut p, Do::Tap(465, 116), "Camera chosen on the desk", &CHOSEN)?;
    turns(&mut p, Do::Tap(465, 116), "Camera", &CAPTURE)?;
    let seen = finder(c, &mut p, MAIN, 80, before)?;
    turns(&mut p, TOP, "the photo's page", &SAVE)?;
    let taken = until_bars(&mut p, "the photo", MAIN, 80, false)?;
    turns(&mut p, TOP, "Camera after the photo is saved", &CAPTURE)?;
    until_bars(&mut p, "the viewfinder after the photo is saved", MAIN, 80, true)?;
    turns(&mut p, LOWEST, "Images", &IMAGES)?;
    let small = until_bars(&mut p, "the photo among the Images", MAIN, 20, false)?;
    // the newest is the first of them
    turns(&mut p, Do::Tap(72, 90), "the photo's page in Images", &IMAGE)?;
    let opened = until_bars(&mut p, "the photo opened", MAIN, small + 20, false)?;
    turns(&mut p, LOWEST, "Images again", &IMAGES)?;
    turns(&mut p, LOWEST, "Camera again", &CAPTURE)?;
    until_bars(&mut p, "the viewfinder again", MAIN, 80, true)?;
    turns(&mut p, Do::Tap(48, 139), "Record", &RECORD)?;
    until_bars(&mut p, "the viewfinder for a clip", MAIN, 80, true)?;
    turns(&mut p, TOP, "Stop", &RECORDS)?;
    records(&mut p)?;
    turns(&mut p, MIDDLE, "Record after the clip is saved", &RECORD)?;
    turns(&mut p, LOWEST, "RealPlayer", &CLIPS)?;
    TOP.to(&mut p)?;
    let played = plays(c, &mut p, RM12, 80)?;
    over(c, &p, "7710", [seen, taken, small, opened, played], t0)
}

/// The trial's line, and that the phone has not fallen on the way.
fn over(c: &mut Checks, p: &Phone, phone: &str, rows: [usize; 5], t0: std::time::Instant) -> Result<(), Failed> {
    say(&format!(
        "omap1_camera {phone}: rows with the bars: viewfinder, photo, small picture, opened, clip played: {rows:?}; \
         over at {}, {:.0} s of host time",
        secs(p.at()),
        t0.elapsed().as_secs_f64()
    ));
    steady(&p.f.s)?;
    c.ok("the photo opened is larger than its small picture", rows[3] > rows[2])
}

fn main() {
    trial::run(vec![
        trial::on_die(
            "omap1: the 9500's cover shows its camera's picture; a photo and a clip are kept, found and shown again",
            RA2,
            true,
            on_the_cover,
        ),
        trial::on_die(
            "omap1: the 7710 shows its camera's picture; a photo and a clip are kept, found and shown again",
            RM12,
            true,
            on_the_desk,
        ),
    ]);
}
