// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' own files (the 7610's and the 6600's, [`PHONES`]) as the apps read them from the flash
//! (`ngfxe_app_files`), held to a file the phone copies there itself. Needs `--features wd2` and each one's die in the die
//! cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4 nhl10-v5.53.0` makes them): a loud skip of the phone without
//! it.
//!
//! The die its build pins, started again as a session runs it with a card of 32 MB made here in its slot, one file on it, no
//! cell on the air, the DSP's own code running (LLE mode), the power key pressed as the factory's procedure presses it. S60's
//! two questions at its first start (the time, the date) are answered with OK; then, by the phone's own menus, its File
//! manager copies the card's file into the phone's memory. The flash goes to the reader as it goes to the page's: whole, then
//! the blocks that changed, every [`EVERY`] of the phone's own time. The trial holds:
//!
//! - before the copy: the phone's memory reads whole, the tones of its ROM and the files it copied out of it at its first
//!   start are all there as pre-built, and no system file is listed;
//! - while the phone writes: the listing stands at every look, and the file is taken only as it is on the card, byte for byte;
//! - after it: the file is listed at the top of the phone's memory, and the same flash read at rest gives it too;
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer.
//!
//! It prints names of its own file and counts, never a byte of the phone's. No firmware byte is kept.

use ngfxe_app_files::PhoneTime;
use ngfxe_app_files::card::{Given, SECTORS_32_MB, new_card};
use ngfxe_app_files::reader::{BLOCK, Head, Reader};
use ngfxe_app_proto::protocol::{FileGroup, FileMark, FilesState, Space};
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::session::Frontend;
use ngfxe_tests::soak::{SECOND, secs};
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
/// How long the walk waits for S60's first question from the start.
const ASKED_BY: u64 = 60 * SECOND;
/// How long the walk waits for a key's answer on the screen.
const DRAWN_BY: u64 = 10 * SECOND;
/// The steps between two hand-overs of the flash to the reader.
const EVERY: u64 = SECOND;
/// How long the copy may take until the reader takes the file \[C:run: the 7610 writes some 0.4 MB a second\].
const TAKEN_BY: u64 = 60 * SECOND;

/// The file on the card, a name no phone has.
const NAME: &str = "Copied.bin";
/// Its bytes: over several blocks of the flash.
const LEN: u32 = 200_001;
/// The tones in the ROM drive of each of [`PHONES`], in the variant its die has \[C:run\].
const TONES: [usize; 2] = [44, 42];
/// The files each of them copies out of its ROM at its first start: four picture messages, and a picture or two \[C:run\].
const COPIED: [usize; 2] = [5, 6];

/// How far down the main menu the folder Tools is, on each of [`PHONES`]; it is the row's second.
const TO_TOOLS: [usize; 2] = [6, 5];

/// The phone in a session, and its files followed.
struct Phone {
    f: Frontend,
    reader: Reader,
    /// The flash as last handed over.
    flash: Vec<u8>,
}

impl Phone {
    /// The session on the die, `card` in its slot.
    fn open(die: Vec<u8>, card: Vec<u8>) -> Result<Phone, Failed> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
        o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
        // no cell on the air, as the factory's runs
        o.net.cell.on = false;
        let inputs = SessionInputs {
            image: Some(Ok(die)),
            media: vec![(MediaSlot(String::from("wd2.mmc")), Ok(card))],
            ..SessionInputs::default()
        };
        let s = Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))?;
        let mut p = Phone {
            f: Frontend::new("wd2_files", s),
            reader: Reader::new("phone"),
            flash: Vec::new(),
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
            if stop != RunStop::Budget {
                return Err(fail(format!(
                    "the session stopped at step {}: {stop:?}",
                    self.f.s.steps()
                )));
            }
        }
        Ok(())
    }

    /// The screen: the RGB888 SHA-256 of the session's frame.
    fn screen(&self) -> String {
        let frames = self.f.s.frames();
        frames
            .first()
            .map_or_else(String::new, |f| sha256_hex(f.rgb).to_string())
    }

    /// Presses `name` and waits for the screen it brings, which `what` names.
    fn moves(&mut self, name: &str, what: &str) -> Result<(), Failed> {
        let was = self.screen();
        let key = self.f.key(name);
        self.f.s.command(Command::Key { key, down: true });
        self.f.drain();
        self.run_to(self.f.s.steps() + HOLD)?;
        self.f.s.command(Command::Key { key, down: false });
        self.f.drain();
        self.until(what, DRAWN_BY, |now| now != was)
    }

    /// Runs until `drawn` holds for the screen and it has stood [`STILL`] steps, for at most `within` steps from now:
    /// `what` names the screen awaited.
    fn until(&mut self, what: &str, within: u64, drawn: impl Fn(&str) -> bool) -> Result<(), Failed> {
        let by = self.f.s.steps() + within;
        let (mut seen, mut since) = (self.screen(), self.f.s.steps());
        loop {
            let now = self.screen();
            if now != seen {
                (seen, since) = (now, self.f.s.steps());
            }
            if drawn(&seen) && self.f.s.steps() - since >= STILL {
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

    /// Hands the flash to the reader: whole the first time, then the blocks that changed.
    fn hand_over(&mut self) -> Result<(), Failed> {
        let now = {
            let media = self.f.s.media();
            let (_, nor) = media.first().ok_or_else(|| fail("the phone has no flash"))?;
            nor.whole()
                .map_err(|e| fail(format!("the flash does not read: {e:?}")))?
                .into_owned()
        };
        let guest_us = self.f.s.status().guest_us;
        let whole = self.flash.len() != now.len();
        let blocks: Vec<u32> = if whole {
            Vec::new()
        } else {
            let pairs = now.chunks(BLOCK).zip(self.flash.chunks(BLOCK));
            let changed = (0u32..).zip(pairs).filter(|(_, (a, b))| a != b);
            changed.map(|(n, _)| n).collect()
        };
        let bytes = if whole {
            now.clone()
        } else {
            let block = |b: &u32| now.chunks(BLOCK).nth(*b as usize).unwrap_or_default();
            blocks.iter().flat_map(block).copied().collect()
        };
        let head = Head {
            whole,
            running: true,
            followed: true,
            guest_us,
            changed: blocks.iter().map(|b| (*b, guest_us)).collect(),
            blocks,
            ..Head::default()
        };
        self.reader.flash(head, bytes);
        self.flash = now;
        Ok(())
    }

    /// How many files of the system's own folders, which no listing has, are listed.
    fn of_the_system(&self) -> usize {
        let rows = self.reader.rows().iter();
        rows.filter(|r| of_the_system(&r.entry.folder)).count()
    }
}

/// The file's bytes: no two of its blocks are alike.
fn content() -> Vec<u8> {
    let mut x = 0x2545_F491_u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    };
    (0..LEN).map(|_| next()).collect()
}

/// Whether the folder `raw` is one of the system's, the installed Java apps' apart.
fn of_the_system(raw: &[String]) -> bool {
    raw.first().is_some_and(|f| f.eq_ignore_ascii_case("System"))
        && !raw.get(1).is_some_and(|f| f.eq_ignore_ascii_case("MIDlets"))
}

/// The phone `build`, the row `phone` of [`PHONES`], on its die with the file on its card, S60's questions answered and the
/// flash handed over: what the module's text holds of the listing before the copy, and how full the phone's memory is.
fn begun(c: &mut Checks, build: &'static str, phone: usize, bytes: &[u8]) -> Result<(Phone, Space), Failed> {
    let die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build}: not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let given = Given {
        path: NAME.to_owned(),
        data: Some(bytes.to_vec()),
        time: None,
    };
    let now = PhoneTime::new(2004, [1, 1, 9, 0, 0]).ok_or_else(|| fail("a time"))?;
    let card = new_card(SECTORS_32_MB, now, &[given]).map_err(|e| fail(format!("the card: {e}")))?;
    let mut p = Phone::open(die, card.to_file())?;
    for (asked, what) in ASKED_SHA256[phone].into_iter().zip(["the time", "the date"]) {
        p.until(&format!("S60's question, {what}"), ASKED_BY, |now| now == asked)?;
        p.moves("lsk", "what follows the question")?;
    }
    p.run_to(p.f.s.steps() + 5 * SECOND)?;

    p.hand_over()?;
    let v = p.reader.view();
    c.eq(
        "the phone's memory reads",
        (FilesState::Ready, None),
        (v.state, v.error),
    )?;
    let (tones, copied): (Vec<_>, Vec<_>) = v
        .files
        .iter()
        .filter(|f| f.view.marks.contains(&FileMark::Prebuilt))
        .partition(|f| f.group == FileGroup::Sounds);
    c.eq("the ROM's tones, pre-built", TONES[phone], tones.len())?;
    c.eq("copied out of the ROM, pre-built", COPIED[phone], copied.len())?;
    c.eq("files of the system listed", 0, p.of_the_system())?;
    let room = v.memory.ok_or_else(|| fail("how full the memory is"))?;
    say(&format!(
        "wd2_files {build}: {} files at {}; {} of {} bytes used",
        v.files.len(),
        secs(p.f.s.steps()),
        room.used,
        room.size
    ));
    Ok((p, room))
}

/// The keys from the idle screen to the copy, in the File manager of the row `phone` of [`PHONES`].
fn asks(p: &mut Phone, phone: usize) -> Result<(), Failed> {
    p.moves("menu", "the main menu")?;
    // the menu is drawn in parts, and a key before it stands is lost
    p.run_to(p.f.s.steps() + 2 * SECOND)?;
    for _ in 0..TO_TOOLS[phone] {
        p.moves("down", "the main menu's next row")?;
    }
    p.moves("right", "the row's second")?;
    p.moves("select", "Tools")?;
    p.run_to(p.f.s.steps() + SECOND)?;
    p.moves("down", "File manager chosen")?;
    p.moves("select", "File manager")?;
    p.run_to(p.f.s.steps() + SECOND)?;
    p.moves("right", "the memory card's files")?;
    p.run_to(p.f.s.steps() + SECOND)?;
    // the card's own folders come first: from the first of the list up is its last
    p.moves("up", "the file chosen")?;
    p.moves("lsk", "its options")?;
    // Open, Send, Delete, Move to folder, Copy to folder
    for _ in 0..4 {
        p.moves("down", "the next option")?;
    }
    p.moves("select", "Copy to folder: the memories")?;
    p.moves("select", "the phone memory's folders")
}

/// Hands the flash over until the reader takes the file, and holds what the module's text says of the listing meanwhile: the
/// steps the file was first seen and taken at.
fn follows(c: &mut Checks, p: &mut Phone, bytes: &[u8]) -> Result<(u64, u64), Failed> {
    let by = p.f.s.steps() + TAKEN_BY;
    let mut seen = None;
    loop {
        p.hand_over()?;
        c.eq(
            "the listing while the phone writes",
            FilesState::Ready,
            p.reader.state(),
        )?;
        let at = p.f.s.steps();
        if let Some(r) = p.reader.rows().iter().find(|r| r.entry.name == NAME) {
            let first = *seen.get_or_insert(at);
            if r.settled {
                c.ok("the file taken is the card's, byte for byte", r.data == bytes)?;
                return Ok((first, at));
            }
        }
        if at > by {
            return Err(fail(format!(
                "by {} the file is not taken; seen from {:?}",
                secs(at),
                seen.map(secs)
            )));
        }
        p.run_to(at + EVERY)?;
    }
}

/// What the module's text holds after the copy, `used` bytes having been in use before it.
fn holds(c: &mut Checks, p: &Phone, bytes: &[u8], used: u64) -> Result<(), Failed> {
    let v = p.reader.view();
    let file = v.files.iter().find(|f| f.view.name.as_deref() == Some(NAME));
    let file = file.ok_or_else(|| fail("the file is not in the view"))?;
    c.eq("its folder", vec!["Phone memory".to_owned()], file.folder.clone())?;
    c.eq("its marks", Vec::<FileMark>::new(), file.view.marks.clone())?;
    c.eq("files of the system listed", 0, p.of_the_system())?;
    let more = v.memory.map_or(0, |m| m.used).saturating_sub(used);
    c.ok(&format!("{more} bytes more are in use"), more >= u64::from(LEN))?;
    let mut r = Reader::new("at rest");
    let head = Head {
        whole: true,
        followed: true,
        ..Head::default()
    };
    r.flash(head, p.flash.clone());
    let same = r.rows().iter().find(|r| r.entry.name == NAME);
    c.ok("the flash at rest gives it too", same.is_some_and(|r| r.data == bytes))
}

/// The copy (the module's text).
fn copies(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let t0 = std::time::Instant::now();
    let phone = PHONES
        .iter()
        .position(|(b, _)| *b == build)
        .ok_or_else(|| fail("no such phone"))?;
    let bytes = content();
    let (mut p, room) = begun(c, build, phone, &bytes)?;
    asks(&mut p, phone)?;
    let asked = p.f.s.steps();
    p.moves("lsk", "the copy begun")?;
    let (seen, taken) = follows(c, &mut p, &bytes)?;
    holds(c, &p, &bytes, room.used)?;
    say(&format!(
        "wd2_files {build}: the copy asked for at {}, the file seen from {}, taken at {}; {:.0} s of host time",
        secs(asked),
        secs(seen),
        secs(taken),
        t0.elapsed().as_secs_f64()
    ));
    Ok(())
}

fn main() {
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!(
            "wd2: a file the {phone} copies into its own memory is read from its flash byte for byte, its listing standing \
             meanwhile"
        );
        trial::on_die(&name, build, false, move |c| copies(c, build))
    };
    trial::run(PHONES.map(phone).into());
}
