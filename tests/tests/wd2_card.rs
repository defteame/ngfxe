// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' memory card and their empty slot (the 7610's and the 6600's, [`PHONES`]). Needs `--features wd2` and
//! each one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a
//! loud skip of the phone without it.
//!
//! *With a card*: the die its build pins, started again as a session runs it with a blank card of 32 MB made here in
//! its slot, no SIM card and no cell on the air, the DSP's own code running (LLE mode), the power key pressed as the
//! factory's procedure presses it. The phone has no pin that tells a card is in; its card driver asks for one when the
//! file system mounts the card's drive \[C:fw: EPBUSM.DLL\]. The run goes on until the card's first sector has been
//! read and two seconds more have passed, at most 60 s of phone time, and holds:
//!
//! - the card's file is among those a frontend reads beside the die (`final.mmc` beside `final.nor`, `ngfxe run`'s);
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - the card powered and started by its driver: the commands it answered, with its identity and its registers asked;
//! - its first sector read through the DMA, a block of the card's;
//! - nothing written to it: a blank card is the phone's to format, and it is not asked to.
//!
//! *With none*: the same die started with nothing in its slot and the default cell on the air, S60's two questions
//! answered, then from the menu Extras and Memory. The view has to say "(no memory card inserted)": the driver's first
//! command has no response and ends without an error, its next gets none in time, and by that the phone knows the empty
//! slot. An error at the first command reads as a corrupted card the phone wants to format.
//!
//! It prints the card's counts, never a sector's bytes. `NGFXE_CARD_BUDGET` (steps) takes the run at least so far, for
//! a look by hand. No firmware byte is kept.

use std::ops::Range;

use ngfxe_assembly::any::AnyNode;
use ngfxe_card::Image;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::{Frontend, steady};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::phone::panel_took_all;
use ngfxe_tests::wd2::{ASKED_SHA256, PHONES};
use ngfxe_tests::{fail, knob, read_image};

/// The run's bound: 60 s of phone time.
const LONGEST: u64 = 60 * SECOND;
/// How far it goes on past the card's first sector read.
const AFTER: u64 = 2 * SECOND;
/// The steps a chunk of the run.
const CHUNK: u64 = SECOND / 4;
/// A card of 32 MB, in sectors of 512 bytes.
const SECTORS: u32 = 32 * 1024 * 2;

/// What the session's node holds of the card: its commands, those it left unanswered, its sectors read and written, and
/// the port's time-outs; and of the port, the writes to it and the commands it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Card {
    commands: u64,
    unanswered: u64,
    read: u64,
    written: u64,
    timeouts: u64,
    writes: u64,
    starts: u64,
}

/// The card's counts as the session's node holds them now; `None` without a WD2 node or a card in its slot.
fn card_of(s: &Session) -> Option<Card> {
    let Some(AnyNode::Wd2(n)) = s.assembled().machine.nodes().first() else {
        return None;
    };
    let d = &n.fab().d;
    let slot = &d.slot;
    let card = slot.card.as_ref()?;
    Some(Card {
        commands: card.n_commands,
        unanswered: card.n_unanswered,
        read: card.n_read,
        written: card.n_written,
        timeouts: slot.run.n_timeouts,
        writes: d.mmc.n_wr.iter().sum(),
        starts: slot.run.n_commands,
    })
}

/// The rows of the display between S60's status pane and its soft keys.
const PANE: Range<usize> = 60..188;
/// [`PANE`] of Extras' Memory view with the slot empty, of each of [`PHONES`]: "(no memory card inserted)" \[C:run\].
const NO_CARD_SHA256: [&str; 2] = [
    "2a4848fe9551124b8a93bc31beee4a3717a2826adabbe7eaedb6bac0c275ebe7",
    "93f9d361aaccc4a8d63f59c91b628ce262b1dabc6fbc5e896aef56ddd1aa61ea",
];
/// The way from the idle screen to that view, Extras' place in the menu being each phone's own.
const TO_MEMORY: [&[(&str, u32)]; 2] = [
    &[
        ("menu", 1),
        ("down", 6),
        ("select", 1),
        ("down", 1),
        ("right", 2),
        ("select", 1),
    ],
    &[
        ("menu", 1),
        ("down", 5),
        ("select", 1),
        ("down", 1),
        ("right", 2),
        ("select", 1),
    ],
];
/// The steps between two looks at the display.
const LOOK: u64 = SECOND / 20;

/// A phone with nothing in its slot, its keys pressed and its display looked at as in an app.
struct Empty {
    f: Frontend,
}

impl Empty {
    fn open(build: &str, die: Vec<u8>) -> Result<Empty, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
        o.sim.spec = String::from(dct4_wd2::SIM);
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            ..SessionInputs::default()
        };
        let s = Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
        let mut p = Empty {
            f: Frontend::new(build, s),
        };
        p.f.drain();
        Ok(p)
    }

    /// Runs `steps` on.
    fn on(&mut self, steps: u64) -> Result<(), Failed> {
        let stop = self.f.s.run(GuestDuration::Steps(steps));
        self.f.drain();
        match stop {
            RunStop::Budget => steady(&self.f.s),
            other => Err(fail(format!(
                "the session stopped at step {}: {other:?}",
                self.f.s.steps()
            ))),
        }
    }

    /// The SHA-256 of the display's `rows`.
    fn rows(&self, rows: Range<usize>) -> String {
        self.f.s.frames().first().map_or_else(String::new, |f| {
            let row = f.rgb.len() / usize::from(f.height);
            sha256_hex(&f.rgb[rows.start * row..rows.end * row]).to_string()
        })
    }

    /// Runs until the display's `rows` have stood for `still`, as `pin` where one is given, 60 s at most.
    fn stands(&mut self, what: &str, rows: Range<usize>, still: u64, pin: Option<&str>) -> Result<(), Failed> {
        let by = self.f.s.steps() + LONGEST;
        let (mut seen, mut stood) = (self.rows(rows.clone()), 0);
        while stood < still || pin.is_some_and(|p| p != seen) {
            if self.f.s.steps() >= by {
                return Err(fail(format!(
                    "{what} is not there after {}: the display's rows {rows:?} are {seen}",
                    secs(LONGEST)
                )));
            }
            self.on(LOOK)?;
            let now = self.rows(rows.clone());
            stood = if now == seen { stood + LOOK } else { 0 };
            seen = now;
        }
        Ok(())
    }

    /// Presses `name` and runs until the display is another and has stood for a second: S60 shows a view's empty pane
    /// first and loses a key pressed then.
    fn press(&mut self, name: &str) -> Result<(), Failed> {
        let (key, before) = (self.f.key(name), self.rows(0..208));
        self.f.s.command(Command::Key { key, down: true });
        self.on(SECOND / 10)?;
        self.f.s.command(Command::Key { key, down: false });
        let by = self.f.s.steps() + LONGEST;
        while self.rows(0..208) == before {
            if self.f.s.steps() >= by {
                return Err(fail(format!("the display is the same {} after {name}", secs(LONGEST))));
            }
            self.on(LOOK)?;
        }
        self.stands(name, 0..208, SECOND, None)
    }
}

/// The die started with nothing in its slot, to Extras' Memory view (the module's text).
fn knows_the_empty_slot(c: &mut Checks, place: usize) -> Result<(), Failed> {
    let build = PHONES[place].0;
    let mut p = Empty::open(build, read_image(build)?)?;
    for asked in ASKED_SHA256[place] {
        p.stands("a question of the first start", 0..208, SECOND / 2, Some(asked))?;
        p.press("lsk")?;
    }
    p.stands("the idle screen", 0..208, 3 * SECOND, None)?;
    for &(key, times) in TO_MEMORY[place] {
        for _ in 0..times {
            p.press(key)?;
        }
    }
    p.stands("the Memory view at rest", PANE, 3 * SECOND, None)?;
    let port = match p.f.s.assembled().machine.nodes().first() {
        Some(AnyNode::Wd2(n)) => {
            let run = &n.fab().d.slot.run;
            Some((run.n_commands, run.n_timeouts))
        }
        _ => None,
    };
    say(&format!(
        "wd2_card {build}: the Memory view at {}; the port's commands and those nobody answered in time: {port:?}",
        secs(p.f.s.steps())
    ));
    c.eq(
        "the Memory view with the slot empty, its middle rows (\"(no memory card inserted)\")",
        p.rows(PANE).as_str(),
        NO_CARD_SHA256[place],
    )?;
    panel_took_all(c, &p.f.s)
}

/// The die started again with a blank card in its slot, run past the card's first sector read (the module's text).
fn reads_the_card(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build}: not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let card = Image::blank(SECTORS).map_err(|e| fail(format!("a blank card: {e}")))?;
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    // no cell on the air, as the factory's runs
    o.net.cell.on = false;
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        media: vec![(MediaSlot(String::from("wd2.mmc")), Ok(card.to_file()))],
        ..SessionInputs::default()
    };
    // the card's file a frontend reads beside the die (`ngfxe run --flash`'s), by the slot's name
    let beside = ngfxe_emu_session::open::media::media_beside(&o, &inputs);
    c.ok(
        &format!("the card's file named beside the die: {beside:?}"),
        beside.iter().any(|(s, p)| s.0 == "wd2.mmc" && p == "final.mmc"),
    )?;
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
    let at_least = knob::budget("NGFXE_CARD_BUDGET", 0);
    let t0 = std::time::Instant::now();
    let mut read_at = None;
    let mut first_command = None;
    // the card's counts as they move, the first few times, and every ten seconds of phone time
    let (mut seen, mut lines) = (Card::default(), 0);
    let (stop, steps) = loop {
        let stop = s.run(GuestDuration::Steps(CHUNK));
        let steps = s.steps();
        let Some(k) = card_of(&s) else {
            return Err(fail("no card in the node's slot"));
        };
        if (k != seen && lines < 24) || steps % (10 * SECOND) < CHUNK {
            say(&format!(
                "wd2_card {build} @{steps} ({}): the port written {} time(s), {} start(s); {} command(s), {} unanswered; \
                 {} sector(s) read, {} written; {} time-out(s)",
                secs(steps),
                k.writes,
                k.starts,
                k.commands,
                k.unanswered,
                k.read,
                k.written,
                k.timeouts
            ));
            (seen, lines) = (k, lines + 1);
        }
        if first_command.is_none() && k.commands > 0 {
            first_command = Some(steps);
        }
        if read_at.is_none() && k.read > 0 {
            read_at = Some(steps);
        }
        let over = !matches!(stop, RunStop::Budget);
        let done = read_at.is_some_and(|at| steps >= at + AFTER);
        if over || steps >= LONGEST.max(at_least) || (done && steps >= at_least) {
            break (stop, steps);
        }
    };
    let k = card_of(&s).unwrap_or_default();
    say(&format!(
        "wd2_card {build}: the run ended at step {steps} ({}; {stop:?}) after {:.0} s of host time; the card's first \
         command by step {first_command:?}, its first sector read by step {read_at:?}; {} command(s), {} unanswered; \
         {} sector(s) read, {} written; {} time-out(s) of the port",
        secs(steps),
        t0.elapsed().as_secs_f64(),
        k.commands,
        k.unanswered,
        k.read,
        k.written,
        k.timeouts
    ));
    c.ok(
        &format!("no stop: the run went its way to step {steps} ({stop:?})"),
        matches!(stop, RunStop::Budget),
    )?;
    steady(&s)?;
    c.ok(
        &format!(
            "the card started by its driver: {} command(s) answered, {} not",
            k.commands - k.unanswered,
            k.unanswered
        ),
        k.commands > k.unanswered && k.commands >= 6,
    )?;
    c.ok(
        &format!(
            "the card's first sector read through the DMA ({} sector(s) read)",
            k.read
        ),
        read_at.is_some(),
    )?;
    c.eq("sectors written to a blank card nobody asked to format", 0, k.written)
}

fn main() {
    let empty = |place: usize| {
        let (build, phone) = PHONES[place];
        let name = format!("wd2: the {phone} with nothing in its slot says that no memory card is inserted");
        trial::on_die(&name, build, false, move |c| knows_the_empty_slot(c, place))
    };
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!(
            "wd2: the {phone} starts a blank card in its slot and reads it: its driver powers and starts the card and \
             reads its first sector through the DMA, writing nothing"
        );
        trial::on_die(&name, build, false, move |c| reads_the_card(c, build))
    };
    let mut all: Vec<_> = PHONES.map(phone).into();
    all.extend((0..PHONES.len()).map(empty));
    trial::run(all);
}
