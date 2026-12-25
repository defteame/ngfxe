// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' memory card (the 7610's and the 6600's, [`PHONES`]). Needs `--features wd2` and each one's die in the
//! die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of the phone
//! without it.
//!
//! The die its build pins, started again as a session runs it with a blank card of 32 MB made here in its slot, no SIM
//! card and no cell on the air, the DSP's own code running (LLE mode), the power key pressed as the factory's procedure
//! presses it. The phone has no pin that tells a card is in; its card driver asks for one when the file system mounts the
//! card's drive \[C:fw: EPBUSM.DLL\]. The run goes on until the card's first sector has been read and two seconds more
//! have passed, at most 60 s of phone time, and holds:
//!
//! - the card's file is among those a frontend reads beside the die (`final.mmc` beside `final.nor`, `ngfxe run`'s);
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - the card powered and started by its driver: the commands it answered, with its identity and its registers asked;
//! - its first sector read through the DMA, a block of the card's;
//! - nothing written to it: a blank card is the phone's to format, and it is not asked to.
//!
//! It prints the card's counts, never a sector's bytes. `NGFXE_CARD_BUDGET` (steps) takes the run at least so far, for
//! a look by hand. No firmware byte is kept.

use ngfxe_assembly::any::AnyNode;
use ngfxe_card::Image;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::steady;
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::PHONES;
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
    let slot = d.slot.as_deref()?;
    Some(Card {
        commands: slot.card.n_commands,
        unanswered: slot.card.n_unanswered,
        read: slot.card.n_read,
        written: slot.card.n_written,
        timeouts: slot.run.n_timeouts,
        writes: d.mmc.n_wr.iter().sum(),
        starts: slot.run.n_commands,
    })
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
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!(
            "wd2: the {phone} starts a blank card in its slot and reads it: its driver powers and starts the card and \
             reads its first sector through the DMA, writing nothing"
        );
        trial::on_die(&name, build, false, move |c| reads_the_card(c, build))
    };
    trial::run(PHONES.map(phone).into());
}
