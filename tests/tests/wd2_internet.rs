// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones (the 7610 and the 6600, [`PHONES`]) on the internet: each opens a page through the operator's
//! gateway, its content adapted and as served, with the phone's direct connections on (as an app starts a new phone)
//! and off: the internet's row (`internet_row`) for the family. Needs `--features wd2` and each one's die in the die
//! cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of the phone
//! without it.
//!
//! The die its build pins, started again as a session runs it with the built-in SIM card in, the default cell on the
//! air and the canned internet (`tests/scenarios/internet`) behind it, the DSP's own code running (LLE mode). Nothing
//! is asked of the network by hand; a cell goes as a person does at a phone's first start:
//!
//! - S60's two questions (the time, the date) are answered with OK;
//! - the operator sends its settings by itself after the first registration, one message with the internet's and the
//!   picture messages': it is opened from its note (Show) and saved (Options, Save; the default settings: Yes);
//! - 0 held at the idle screen opens the operator's page;
//! - from the bookmarks the address of a site of the canned internet ([`SITE`]) is typed and opened: its deck and the
//!   pictures in it come through the gateway, 200 OK, passed as they are or, as served, over the site's https. The site
//!   is one that speaks `https://` alone, as most do, and the gateway fetches it so;
//! - the deck's second link opens the site's page in HTML, which the gateway makes into one the phone reads, or hands
//!   over as served;
//! - no connection goes past the gateway ([`PAST`]): these browsers look a name up and open the site themselves where
//!   their access point names no proxy, and direct connections would carry them there, the page unadapted;
//! - the deck and the page stand on the screen ([`DECK`], [`PAGE`]), and the phone has not stopped on the way.
//!
//! Each key waits for a screen that stands, never for a count of steps: a view S60 has not drawn whole drops keys. On
//! the way through the settings it waits for the very view ([`Phone::shows`]): a note or a bar may stand there too, and
//! it drops the key meant for what comes next.
//! The cell with a new phone's settings in an app (the content adapted, direct connections on) is the default tier's,
//! the rest the long tier's (ignored here).
//!
//! A view that never comes ends its cell with the view's name, and the cell's last screen is left as a PPM, its path
//! printed. `NGFXE_INTERNET_ROW_KEEP` keeps each cell's two screens too, each a PPM. It prints the network's lines for the pages,
//! never a firmware byte.

use std::ops::Range;

use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{Content, ImageSource, Internet, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_host_fetch::{Canned, Internet as _, NetOutcome};
use ngfxe_testkit::corpus::repo_root;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::phone::panel_took_all;
use ngfxe_tests::wd2::{ASKED_SHA256, PHONES};
use ngfxe_tests::{fail, read_image};

/// The canned internet's site the phone opens: a deck with two pictures and links to a page in XHTML Mobile Profile and
/// one in HTML.
const SITE: &str = "mix.test";
/// What the phone asks of [`SITE`], in order: the deck, the deck's second picture, the page in HTML.
const ASKED: [&str; 3] = ["/", "/bars.gif", "/web.html"];
/// How long a key is held.
const HOLD: u64 = SECOND / 10;
/// How long 0 is held for the browser.
const HELD: u64 = SECOND * 4 / 5;
/// The steps between two looks at the screen.
const LOOK: u64 = SECOND / 20;
/// How long a screen stands unchanged before the next key: S60 draws a view in parts, and its animated windows (a
/// question, "Connecting") move more often than this.
const STILL: u64 = SECOND;
/// How long a page stands unchanged before it is taken as whole: its last picture still comes over the air for seconds
/// after the gateway has handed it over, and nothing on the screen moves meanwhile \[C:run\].
const WHOLE: u64 = 8 * SECOND;
/// How long the walk waits for each of S60's questions from the start.
const ASKED_BY: u64 = 60 * SECOND;
/// How long the operator's settings may take: 15 s after the registration, then a few seconds a message.
const SETTINGS_BY: u64 = 60 * SECOND;
/// How long a key's view may take to stand.
const DRAWN_BY: u64 = 15 * SECOND;
/// How long a page may take, the connection's start included.
const PAGE_BY: u64 = 40 * SECOND;

/// How long the phone may take to save the settings.
const SAVED_BY: u64 = 60 * SECOND;

/// The rows of the panel from the note "1 new message" down, its keys included, and their RGB888 SHA-256 on each of
/// [`PHONES`].
const NOTE: (Range<usize>, [&str; 2]) = (
    150..208,
    [
        "4aa0d85dad15476ab4d74a9cecdcbef8cc5f0a1cf53599421ce588eb593f7839",
        "395404ff4c07101f32d14199792b68c1784b6bbfbbb6eb59126ff3658c945149",
    ],
);
/// The settings' message opened, likewise: its title and the first line of its text, above the settings' names.
const MESSAGE: (Range<usize>, [&str; 2]) = (
    0..96,
    [
        "33ead8912baf962cdd474602fe86526220d637ee6eab2d1f426e1435f320b92d",
        "7c242019cf7e3f9d072caed566f4b91573c3e89233332c381a66baab3c5ac1b0",
    ],
);
/// "Set as default settings?" over it, the whole panel.
const DEFAULTS_ASKED: (Range<usize>, [&str; 2]) = (
    0..208,
    [
        "7f074f1664d31c78ad1c6d5e76bf49855c4af5218647cc3001a361510866dc0c",
        "75e8b48b384ddcd744a6a4957328605dcfa9586f142fbce854b42ebe6490f6ef",
    ],
);
/// The operator's page in the browser.
const HOME: (Range<usize>, [&str; 2]) = (
    0..208,
    [
        "263d1b54d0510ffe9c98f2d18e2aa0b80e4c10cc2ec37c4b34944d99dda97637",
        "0b4ff3f9035b0db105c340c8ac7db0c3a98e6a6d152d59c11541064b5f202b3d",
    ],
);

/// The relay's lines: a connection that goes past the operator's gateway.
const PAST: &str = "the relay: ";

/// The settings of the content: each with its name and what the gateway's line says of each of [`ASKED`].
const CONTENTS: [(Content, &str, [&str; 3]); 2] = [
    (
        Content::Adapted,
        "adapted",
        [
            "(the internet: passed, ",
            "(the internet: passed, ",
            "(the internet: page 1 of 1, ",
        ],
    ),
    (
        Content::Served,
        "as served",
        ["(the internet: as served, over the site's https, "; 3],
    ),
];

/// The deck on the screen, the frame's RGB888 SHA-256, on each of [`PHONES`]: the same in every cell.
const DECK: [&str; 2] = [
    "cc41b9a818161c18b3106d5431ccdb30c69f3618057b0cffec3b85fd8c2f1eb6",
    "d5419c8bdd9056686eb647f50d288b48d4fe182058f7e3ff4a57c1a278d33ea6",
];
/// The page in HTML on the screen likewise, in each of [`CONTENTS`]: the same with direct connections and without.
const PAGE: [[&str; 2]; 2] = [
    [
        "7c642915c43cc13c58c056b63233577438c3f7ed53585a75a3568cb5d028a7c2",
        "a0ed4a301240b7d9a35254c7c69a0ae286262584601ddc6f1f5effc70434835f",
    ],
    [
        "6f9e53ef29e6f81858bd08e00b1192949b8c18b103083293f57482cf68e1d0ed",
        "f90f5b42b7585bb8d9221641c8fcda1ae1182864f912cf10f25e127bae8a5627",
    ],
];

/// The keys that write an address: each key and its letters in the order its presses give them.
const LETTERS: [(&str, &str); 9] = [
    ("1", "."),
    ("2", "abc"),
    ("3", "def"),
    ("4", "ghi"),
    ("5", "jkl"),
    ("6", "mno"),
    ("7", "pqrs"),
    ("8", "tuv"),
    ("9", "wxyz"),
];

/// The phone in a session, the canned internet behind its network.
struct Phone {
    s: Session,
    internet: Canned,
    /// The network's lines so far.
    lines: Vec<String>,
}

impl Phone {
    /// The session on `die`, as an app opens one, its pages as `content`, its direct connections on or off.
    fn open(die: Vec<u8>, content: Content, direct: bool) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
        o.sim.spec = String::from(dct4_wd2::SIM);
        o.net.cell.gprs = true;
        o.net.cell.internet = Internet::Host;
        o.net.cell.content = content;
        o.net.cell.relay = direct;
        // the clock is the phone's own: no time from the network moves the screens
        o.net.cell.time.on = false;
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            ..SessionInputs::default()
        };
        Ok(Phone {
            s: Session::open_app(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?,
            internet: Canned::from_dir(&repo_root().join("tests").join("scenarios").join("internet")).map_err(fail)?,
            lines: Vec::new(),
        })
    }

    /// Runs `steps`, which nothing may stop, a [`LOOK`] at a time: the host's asks answered, the network's lines kept.
    fn on(&mut self, steps: u64) -> Result<(), Failed> {
        let to = self.s.steps() + steps;
        let mut events = Vec::new();
        while self.s.steps() < to {
            match self.s.run(GuestDuration::Steps(LOOK.min(to - self.s.steps()))) {
                RunStop::Budget => {}
                stop => return Err(fail(format!("step {}: the run stopped: {stop:?}", self.s.steps()))),
            }
            self.s.drain_events(&mut events);
            for e in events.drain(..) {
                match e {
                    Event::InternetRequest(r) => {
                        let mut answer = self.internet.answer(&r);
                        // the site sends every visitor to its https address, and the host follows
                        if let NetOutcome::Page { url, .. } = &mut answer.outcome
                            && let Some(rest) = url.strip_prefix("http://")
                        {
                            *url = format!("https://{rest}");
                        }
                        self.s.command(Command::InternetAnswer(Box::new(answer)));
                    }
                    Event::Net(n) => self.lines.push(n.line.text.clone()),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Holds the key `name` for `hold` steps.
    fn hold(&mut self, name: &str, hold: u64) -> Result<(), Failed> {
        let pad = self.s.keypad().ok_or_else(|| fail("no keypad"))?;
        let key = ngfxe_emu_script::keys::id_of(pad, name).ok_or_else(|| fail(format!("no key {name}")))?;
        self.s.command(Command::Key { key, down: true });
        self.on(hold)?;
        self.s.command(Command::Key { key, down: false });
        self.on(HOLD)
    }

    /// The screen's RGB888 SHA-256.
    fn screen(&self) -> String {
        self.s
            .frames()
            .first()
            .map_or_else(String::new, |f| sha256_hex(f.rgb).to_string())
    }

    /// The RGB888 SHA-256 of the screen's `rows`.
    fn rows(&self, rows: &Range<usize>) -> String {
        self.s.frames().first().map_or_else(String::new, |f| {
            let row = 3 * f.width as usize;
            sha256_hex(&f.rgb[rows.start * row..rows.end * row]).to_string()
        })
    }

    /// The screen: a PPM and its RGB888 SHA-256.
    fn kept(&self) -> (Vec<u8>, String) {
        let mut ppm = Vec::new();
        if let Some(f) = self.s.frames().first() {
            ppm = format!("P6 {} {} 255\n", f.width, f.height).into_bytes();
            ppm.extend_from_slice(f.rgb);
        }
        (ppm, self.screen())
    }

    /// Runs until the screen has stood for `still` and `there` holds for it, for at most `within` steps: `what` names
    /// the screen awaited.
    fn stands(&mut self, what: &str, still: u64, within: u64, there: impl Fn(&str) -> bool) -> Result<(), Failed> {
        let by = self.s.steps() + within;
        let (mut seen, mut since) = (self.screen(), self.s.steps());
        loop {
            self.on(LOOK)?;
            let now = self.screen();
            if now != seen {
                (seen, since) = (now, self.s.steps());
            }
            if self.s.steps() - since >= still && there(&seen) {
                return Ok(());
            }
            if self.s.steps() >= by {
                return Err(fail(format!(
                    "by step {by} the screen is not {what}: its sha256 is {seen}"
                )));
            }
        }
    }

    /// Runs until the rows of `pin` are the phone's at `at` and the screen stands, for at most `within` steps: `what`
    /// names the view awaited. Where a note or a bar may stand in between, a screen that stands is not enough.
    fn shows(
        &mut self,
        what: &str,
        (rows, pins): &(Range<usize>, [&str; 2]),
        at: usize,
        within: u64,
    ) -> Result<(), Failed> {
        let by = self.s.steps() + within;
        while self.rows(rows) != pins[at] {
            if self.s.steps() >= by {
                return Err(fail(format!(
                    "by step {by} the screen is not {what}: its rows {rows:?} have the sha256 {}",
                    self.rows(rows)
                )));
            }
            self.on(LOOK)?;
        }
        self.stands(what, STILL, DRAWN_BY, |_| true)?;
        if self.rows(rows) != pins[at] {
            return Err(fail(format!(
                "step {}: {what} did not stay on the screen",
                self.s.steps()
            )));
        }
        Ok(())
    }

    /// Presses each of `keys`, the screen standing after each.
    fn press(&mut self, keys: &[&str]) -> Result<(), Failed> {
        for key in keys {
            self.hold(key, HOLD)?;
            self.stands(&format!("standing after {key}"), STILL, DRAWN_BY, |_| true)?;
        }
        Ok(())
    }

    /// Writes `address` with the digit keys, no two letters after one another on one key.
    fn write(&mut self, address: &str) -> Result<(), Failed> {
        for c in address.chars() {
            let (key, presses) = LETTERS
                .iter()
                .find_map(|(key, letters)| letters.find(c).map(|n| (*key, n + 1)))
                .ok_or_else(|| fail(format!("no key writes {c:?}")))?;
            for _ in 0..presses {
                self.hold(key, HOLD)?;
            }
        }
        self.on(2 * SECOND)
    }

    /// Runs until the network has said a line that holds every one of `words` and that `there` takes, for at most
    /// `within` steps: the line.
    fn says(&mut self, words: &[&str], within: u64, there: impl Fn(&str) -> bool) -> Result<String, Failed> {
        let by = self.s.steps() + within;
        loop {
            let of = |l: &&String| words.iter().all(|w| l.contains(w)) && there(l);
            if let Some(l) = self.lines.iter().find(of) {
                return Ok(l.clone());
            }
            if let Some(l) = self.lines.iter().find(|l| l.contains(PAST)) {
                return Err(fail(format!("a connection went past the operator's gateway: {l}")));
            }
            if self.s.steps() >= by {
                return Err(fail(format!(
                    "by step {by} the network has not said {words:?}; its last lines: {:#?}",
                    &self.lines[self.lines.len().saturating_sub(12)..]
                )));
            }
            self.on(LOOK)?;
        }
    }
}

/// Whether `line` is the last short message's of several: "(message 3 of 3)".
fn last_message(line: &str) -> bool {
    line.rsplit_once("(message ")
        .and_then(|(_, n)| n.strip_suffix(')'))
        .and_then(|n| n.split_once(" of "))
        .is_some_and(|(n, of)| n == of)
}

/// One cell: the phone at `at` in [`PHONES`], [`CONTENTS`]' `cell`, its direct connections on or off (the module's
/// text). A cell that fails leaves its last screen, a PPM, and says where.
fn page(c: &mut Checks, at: usize, cell: usize, direct: bool) -> Result<(), Failed> {
    let (build, _) = PHONES[at];
    let mut p = Phone::open(read_image(build)?, CONTENTS[cell].0, direct)?;
    let dir = TempDir::new("wd2-internet")
        .map_err(fail)?
        .keep_if("NGFXE_INTERNET_ROW_KEEP");
    let r = walk(c, &mut p, &dir, at, cell, direct);
    if r.is_err() {
        let last = dir.write(&format!("{build}-{cell}-last.ppm"), &p.kept().0);
        say(&format!("wd2_internet {build}: the last screen: {last:?}"));
    }
    dir.finish(r)
}

/// The walk of a cell on `p`, its two screens written to `dir`.
fn walk(c: &mut Checks, p: &mut Phone, dir: &TempDir, at: usize, cell: usize, direct: bool) -> Result<(), Failed> {
    let (build, _) = PHONES[at];
    let (_, name, words) = CONTENTS[cell];
    let t0 = std::time::Instant::now();
    for asked in ASKED_SHA256[at] {
        p.stands(&format!("the question {asked}"), STILL, ASKED_BY, |now| now == asked)?;
        p.hold("lsk", HOLD)?;
    }
    // the operator's settings, unasked: Show, Options, Save, as the default ones
    p.says(&["NET  settings delivered to the phone"], SETTINGS_BY, last_message)?;
    p.shows("the note of a new message", &NOTE, at, DRAWN_BY)?;
    p.hold("lsk", HOLD)?;
    p.shows("the settings' message", &MESSAGE, at, DRAWN_BY)?;
    p.press(&["lsk"])?;
    // "Saving settings" may stand before the question, and "Saved" may after it
    p.hold("select", HOLD)?;
    p.shows("the question for the default settings", &DEFAULTS_ASKED, at, SAVED_BY)?;
    p.hold("lsk", HOLD)?;
    p.shows("the message again, its settings saved", &MESSAGE, at, SAVED_BY)?;
    p.press(&["end"])?;
    p.hold("0", HELD)?;
    p.says(
        &["the operator's gateway", "GET http://10.64.0.1/ -> 200 OK"],
        PAGE_BY,
        |_| true,
    )?;
    p.shows("the operator's page", &HOME, at, DRAWN_BY)?;
    // Options, Bookmarks, where a letter opens the address field
    p.press(&["lsk", "down", "select"])?;
    p.write(SITE)?;
    p.hold("select", HOLD)?;
    let mut said = Vec::new();
    let mut asked = |p: &mut Phone, n: usize| {
        let got = format!("://{SITE}{} -> 200 OK", ASKED[n]);
        said.push(p.says(&["the operator's gateway", &got, words[n]], PAGE_BY, |_| true)?);
        Ok::<(), Failed>(())
    };
    asked(p, 0)?;
    asked(p, 1)?;
    p.stands("the deck", WHOLE, PAGE_BY, |_| true)?;
    let deck = p.kept();
    // the deck's second link
    p.press(&["down"])?;
    p.hold("select", HOLD)?;
    asked(p, 2)?;
    p.stands("the page", WHOLE, PAGE_BY, |_| true)?;
    let screens = [deck, p.kept()];
    for ((ppm, _), what) in screens.iter().zip(["deck", "page"]) {
        dir.write(&format!("{build}-{cell}-{what}.ppm"), ppm).map_err(fail)?;
    }
    let screens = screens.each_ref().map(|(_, sha256)| sha256.as_str());
    say(&format!(
        "wd2_internet {build} {name}, direct connections {}: the page at {}, {:.0} s of host time; {}; the screens \
         {screens:?}",
        if direct { "on" } else { "off" },
        secs(p.s.steps()),
        t0.elapsed().as_secs_f64(),
        said.join("; ")
    ));
    let past = p.lines.iter().filter(|l| l.contains(PAST)).count();
    c.eq("connections past the operator's gateway", past, 0)?;
    c.eq(
        "the deck and the page on the screen",
        screens,
        [DECK[at], PAGE[at][cell]],
    )?;
    panel_took_all(c, &p.s)
}

fn main() {
    let mut trials: Vec<Trial> = Vec::new();
    for (at, (build, phone)) in PHONES.into_iter().enumerate() {
        for (cell, (_, name, _)) in CONTENTS.into_iter().enumerate() {
            for direct in [true, false] {
                let name = format!(
                    "wd2: the {phone} opens a page of the internet through the operator's gateway, the content {name}, \
                     its direct connections {}, with the settings the operator sent at its first start",
                    if direct { "on" } else { "off" }
                );
                // the long tier's: every setting but a new phone's in an app
                let long = cell != 0 || !direct;
                trials.push(trial::on_die(&name, build, long, move |c| page(c, at, cell, direct)));
            }
        }
    }
    trial::run(trials);
}
