// SPDX-License-Identifier: MPL-2.0

//! The WD2 phones' own drive C: (the 7610's and the 6600's, [`PHONES`]) when its flash blocks are erased and used again.
//! Needs `--features wd2` and each one's die in the die cache (`NGFXE_CACHE`; `ngfxe factory build rh51-v4.0421.4
//! nhl10-v5.53.0` makes them): a loud skip of the phone without it.
//!
//! The drive is a log: what a file held before stays in its block until the phone's flash driver moves the block's
//! current entries to the spare one and erases it \[C:fw: MEDINT.PDD\]. A new phone has most of its blocks blank, so
//! that starts only after long use. The trial lays it into the die its build pins: the blocks its procedure left blank,
//! but for the last few, are filled as a file leaves them that was copied to the phone and deleted ([`lay_dead`]).
//!
//! The die is then started as a session runs it, the DSP's own code running (LLE mode), a cell on the air and the
//! built-in card in, the power key pressed as the factory's procedure presses it. The run goes on until S60's idle
//! screen stands, [`ERASES`] blocks have been erased and the drive is whole with no erase under way, at most
//! [`LONGEST`]: while the driver cleans a block, its entries lie in two and no block is spare. It holds:
//!
//! - no stop: no reset of the chip, no power-off, nothing the machine's models do not answer;
//! - S60's idle screen, as a drive with room gives it;
//! - the driver erased blocks of the drive;
//! - the drive is whole: every block's header, every number once, one spare, every entry's sum and its data's
//!   ([`faults`]);
//! - no entry was lost ([`lost`]) at any chunk's end from the first erase on, for the driver erases a damaged block, too.
//!
//! A flash chip that gives its status instead of its data in all of its banks while one of them erases fails it: the
//! driver reads the drive's other blocks meanwhile, and writes on what it read.
//!
//! It prints counts, never a byte of the drive. No firmware byte is kept.

use core::ops::Range;
use std::collections::BTreeMap;

use ngfxe_assembly::any::AnyNode;
use ngfxe_digest::crc::crc32;
use ngfxe_digest::sha256_hex;
use ngfxe_emu_factory::procedure::dct4_wd2;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::soak::{SECOND, secs};
use ngfxe_tests::wd2::PHONES;
use ngfxe_tests::wd2::phone::{idles, panel_took_all};
use ngfxe_tests::{fail, read_image};

/// The run's bound: two minutes of phone time.
const LONGEST: u64 = 120 * SECOND;
/// The steps a chunk of the run.
const CHUNK: u64 = SECOND / 4;
/// The blocks the driver erases before the drive is read.
const ERASES: u64 = 4;

/// A block of the drive: a sector of the chip.
const BLOCK: usize = 0x1_0000;
/// An entry of a block's log.
const ENTRY: usize = 28;
/// The first entry's place in its block, after the block's header: it gives the block its number.
const START: usize = 0x30;
/// The place of a block's running number in its header; its first entry gives it again.
const RUNNING: usize = 8;
/// The place of a block's header's sum.
const HEADER_SUM: usize = 0x2C;
/// The state's bits that a live entry has set.
const LIVE: u32 = 0x0C;
/// The type of an entry with a file's record.
const RECORD: u32 = 0x81;
/// The type of an entry with a file's data.
const DATA: u32 = 0x84;
/// The first entry that the trial lays: the third, after the two each block begins with.
const FIRST_LAID: usize = START + 2 * ENTRY;
/// The bytes of a laid entry's data, and the entries laid in a block.
const LAID: (usize, usize) = (512, 120);

/// Where a phone's drive lies, and how far the trial fills it: from the first block that the procedure left blank
/// ([`first_blank`]).
struct Drive {
    /// Its place in the die's file.
    image: Range<usize>,
    /// The chip that holds it, and its place there.
    chip: (usize, usize),
    /// The block after the last one filled.
    filled_to: usize,
}

/// The drives of [`PHONES`], in their order \[C:fw: the partitions each one's media driver gives the file server\].
const DRIVES: [Drive; 2] = [
    Drive {
        image: 0x0200_0000..0x0280_0000,
        chip: (2, 0),
        filled_to: 111,
    },
    Drive {
        image: 0x00A0_0000..0x0100_0000,
        chip: (1, 0x0020_0000),
        filled_to: 85,
    },
];

/// The drive's sum of `data`: CRC-32 without its last inversion \[C:run: the pinned dies' own entries\].
fn sum(data: &[u8]) -> u32 {
    !crc32(data)
}

/// An entry's own sum: its first 24 bytes, of the state byte only bit 0, since the driver clears the others later.
fn entry_sum(e: &[u8]) -> u32 {
    let mut b: Vec<u8> = e.iter().take(24).copied().collect();
    if let Some(state) = b.first_mut() {
        *state &= 1;
    }
    sum(&b)
}

/// The little-endian word at `at`; all ones past the end, as blank flash.
fn word(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .and_then(|w| w.try_into().ok())
        .map_or(u32::MAX, u32::from_le_bytes)
}

/// An entry with its own sum behind it: the state, the type and the generation, the sequence, the file and its block; the
/// place of its data in halfwords and its length; the data's sum.
fn entry(words: [u32; 4], data: (u16, u16), data_sum: u32) -> Vec<u8> {
    let mut e = Vec::with_capacity(ENTRY);
    for w in words {
        e.extend_from_slice(&w.to_le_bytes());
    }
    e.extend_from_slice(&data.0.to_le_bytes());
    e.extend_from_slice(&data.1.to_le_bytes());
    e.extend_from_slice(&data_sum.to_le_bytes());
    e.extend_from_slice(&entry_sum(&e).to_le_bytes());
    e
}

/// The drive's first block with no more than the two entries each block begins with.
fn first_blank(d: &[u8]) -> Option<usize> {
    d.chunks_exact(BLOCK)
        .position(|b| b.iter().skip(FIRST_LAID).all(|x| *x == 0xFF))
}

/// Fills the drive's blocks `filled` as a file leaves them that was copied to it and deleted: each block [`LAID`]'s
/// entries, in the state the driver gives an entry that is out of date.
///
/// The driver reads the log in the order of the blocks' running numbers, on from its last checkpoint, and looks for the
/// file of each entry it meets there. So the blocks filled come first and the live ones after them, as if the file had
/// come and gone before: the running numbers are given again, and nothing else of the blocks changes.
fn lay_dead(d: &mut [u8], filled: Range<usize>) -> Result<(), Failed> {
    let (bytes, count) = LAID;
    let blocks = d.len() / BLOCK;
    for n in filled.clone() {
        for i in 0..count {
            let at = BLOCK - bytes * (i + 1);
            let data = vec![(n + i) as u8; bytes];
            // an entry's sequence is its slot's, but the third slot's, which is the first the driver fills
            let sequence = 0x8000_0001 + (i + usize::from(i > 0)) as u32;
            let part = ((n - filled.start) * count + i) as u32;
            let words = [0x0001_8443, sequence, 0x7001, part];
            put(d, n * BLOCK + at, &data, true)?;
            put(
                d,
                n * BLOCK + FIRST_LAID + ENTRY * i,
                &entry(words, ((at / 2) as u16, bytes as u16), sum(&data)),
                true,
            )?;
        }
    }
    let order = filled.clone().chain(0..filled.start).chain(filled.end..blocks);
    for (k, n) in order.enumerate() {
        let running = (k as u32 + 1).to_le_bytes();
        let at = n * BLOCK;
        put(d, at + RUNNING, &running, false)?;
        let header = sum(d.get(at..at + HEADER_SUM).unwrap_or_default());
        put(d, at + HEADER_SUM, &header.to_le_bytes(), false)?;
        // the spare block has no first entry
        if word(d, at + START) != u32::MAX {
            put(d, at + START + 8, &running, false)?;
            let own = entry_sum(d.get(at + START..at + START + ENTRY).unwrap_or_default());
            put(d, at + START + 24, &own.to_le_bytes(), false)?;
        }
    }
    Ok(())
}

/// Writes `from` at `at`; where `blank`, only over blank flash.
fn put(d: &mut [u8], at: usize, from: &[u8], blank: bool) -> Result<(), Failed> {
    let to = d
        .get_mut(at..at + from.len())
        .ok_or_else(|| fail(format!("no room at {at:#x}")))?;
    if blank && to.iter().any(|x| *x != 0xFF) {
        return Err(fail(format!(
            "the drive is not blank at {at:#x}: the trial's layout is not this die's"
        )));
    }
    to.copy_from_slice(from);
    Ok(())
}

/// The entries of a block, each with its place: they grow up from the header, their data down from the block's end. An
/// entry moved keeps its place, so a block may have blank ones between, which are left out.
fn entries(b: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let (mut at, mut low) = (START, BLOCK);
    core::iter::from_fn(move || {
        while at + ENTRY <= low {
            let e = b.get(at..at + ENTRY)?;
            at += ENTRY;
            if e.iter().any(|x| *x != 0xFF) {
                let place = word(e, 16);
                if place >> 16 != 0 && entry_sum(e) == word(e, 24) {
                    low = low.min((place & 0xFFFF) as usize * 2);
                }
                return Some((at - ENTRY, e));
            }
        }
        None
    })
}

/// What is wrong with the drive: nothing of a whole one. A driver stopped between two writes may leave more than this
/// allows, so the trial looks again at the next chunk's end.
fn faults(d: &[u8]) -> Vec<String> {
    let blocks = d.len() / BLOCK;
    let mut out = Vec::new();
    let mut numbers = vec![0u32; blocks];
    let mut spare = 0;
    for (n, b) in d.chunks_exact(BLOCK).enumerate() {
        if sum(b.get(..HEADER_SUM).unwrap_or_default()) != word(b, HEADER_SUM) {
            out.push(format!("block {n}: its header's sum"));
            continue;
        }
        if word(b, START) == u32::MAX {
            spare += 1;
            continue;
        }
        match numbers.get_mut(word(b, START + 16) as usize) {
            Some(k) => *k += 1,
            None => out.push(format!("block {n}: no number")),
        }
        for (at, e) in entries(b) {
            if entry_sum(e) != word(e, 24) {
                out.push(format!("block {n}: the sum of the entry at {at:#x}"));
                continue;
            }
            let place = word(e, 16);
            let (from, len) = ((place & 0xFFFF) as usize * 2, (place >> 16) as usize);
            if len != 0 && b.get(from..from + len).is_none_or(|data| sum(data) != word(e, 20)) {
                out.push(format!("block {n}: the sum of the data at {from:#x}"));
            }
        }
    }
    if spare != 1 {
        out.push(format!("{spare} spare blocks"));
    }
    // the spare block has no number: the others have 0 to the last but one, each once
    for (k, n) in numbers.iter().enumerate().take(blocks.saturating_sub(1)) {
        if *n != 1 {
            out.push(format!("the number {k} given to {n} blocks"));
        }
    }
    out
}

/// The entries of the drive that are lost: every bit of their state is cleared, and no live entry of the same file, type
/// and block follows. A driver that read a chip's status for the drive's data leaves such a one, and what it held is
/// gone, a file's record or the drive's list of them, though every sum is right \[C:run: only drives so damaged have
/// one\].
fn lost(d: &[u8]) -> Vec<String> {
    let mut order: Vec<(u32, usize, &[u8])> = d
        .chunks_exact(BLOCK)
        .enumerate()
        .filter(|(_, b)| word(b, START) != u32::MAX)
        .map(|(n, b)| (word(b, RUNNING), n, b))
        .collect();
    order.sort_unstable_by_key(|(running, ..)| *running);
    let mut cleared = BTreeMap::new();
    for (n, b) in order.into_iter().map(|(_, n, b)| (n, b)) {
        for (at, e) in entries(b) {
            let head = word(e, 0);
            let (state, kind) = (head & 0xFF, head >> 8 & 0xFF);
            let what = (word(e, 8), kind, word(e, 12));
            if state == 0 {
                cleared.insert(what, (n, at));
            } else if state & LIVE == LIVE && (kind == RECORD || kind == DATA) {
                cleared.remove(&what);
            }
        }
    }
    cleared
        .into_iter()
        .map(|((file, kind, part), (n, at))| {
            format!("block {n}: the entry at {at:#x} is lost (file {file:#x}, type {kind:#x}, block {part})")
        })
        .collect()
}

/// What the session's node holds of the drive's chip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Chip {
    erases: u64,
    programs: u64,
    suspends: u64,
    busy: bool,
}

/// The chip's counts now, and what `read` makes of the drive's bytes.
fn chip_of<T>(s: &Session, d: &Drive, read: impl FnOnce(Chip, &[u8]) -> T) -> Option<(Chip, T)> {
    let Some(AnyNode::Wd2(n)) = s.assembled().machine.nodes().first() else {
        return None;
    };
    let fab = n.fab();
    let a = fab.d.nor.get(d.chip.0)?;
    let bytes = a.die(&fab.mem.stores).get(d.chip.1..d.chip.1 + d.image.len())?;
    let chip = Chip {
        erases: a.nor.n_erase,
        programs: a.nor.n_program,
        suspends: a.nor.n_suspend,
        busy: a.nor.op != 0,
    };
    Some((chip, read(chip, bytes)))
}

/// The die started with its drive used up but for the last blocks (the module's text).
fn uses_its_drive_again(c: &mut Checks, build: &'static str) -> Result<(), Failed> {
    let phone = PHONES.iter().position(|(b, _)| *b == build);
    let (Some(drive), Some(at)) = (phone.and_then(|k| DRIVES.get(k)), phone) else {
        return Err(fail("no such phone"));
    };
    let mut die = read_image(build)?;
    let (_, b) = ngfxe_catalogue::CATALOGUE
        .build(build)
        .ok_or_else(|| fail(format!("{build}: not registered")))?;
    c.eq(
        "the die the build pins",
        Some(sha256_hex(&die).to_string().as_str()),
        b.reference_die(),
    )?;
    let d = die
        .get_mut(drive.image.clone())
        .ok_or_else(|| fail("the die is too short for its drive"))?;
    c.eq(
        "faults of the drive as the procedure left it",
        Vec::<String>::new(),
        faults(d),
    )?;
    let first = first_blank(d).ok_or_else(|| fail("no blank block in the drive"))?;
    c.ok(
        &format!("the drive's blocks {first} to {} are filled", drive.filled_to - 1),
        first < drive.filled_to,
    )?;
    lay_dead(d, first..drive.filled_to)?;
    c.eq("faults of the drive as laid", Vec::<String>::new(), faults(d))?;

    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("final.nor"))));
    o.machine.power_hold = Some(dct4_wd2::POWER_PRESS);
    o.sim.spec = String::from(dct4_wd2::SIM);
    let inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).map_err(|e| fail(format!("the session: {:?}", e.lines)))?;
    let t0 = std::time::Instant::now();
    let (mut seen, mut idle_at) = (0, None);
    let (stop, chip, found, gone) = loop {
        let stop = s.run(GuestDuration::Steps(CHUNK));
        let steps = s.steps();
        // what the drive answers while a block is being erased is not read
        let (chip, read) = chip_of(&s, drive, |c, d| {
            (c.erases > 0 && !c.busy).then(|| (faults(d), lost(d)))
        })
        .ok_or_else(|| fail("no drive in the session's node"))?;
        if chip.erases != seen {
            say(&format!(
                "wd2_flash {build} @{steps} ({}): {} erase(s), {} word(s) programmed, {} suspend(s)",
                secs(steps),
                chip.erases,
                chip.programs,
                chip.suspends
            ));
            seen = chip.erases;
        }
        if idle_at.is_none() && idles(&s, at) {
            idle_at = Some(steps);
        }
        let last = !matches!(stop, RunStop::Budget) || steps >= LONGEST;
        match read {
            Some((found, gone)) => {
                let whole = idle_at.is_some() && chip.erases >= ERASES && found.is_empty();
                if last || whole || !gone.is_empty() {
                    break (stop, chip, found, gone);
                }
            }
            None if last => {
                break (
                    stop,
                    chip,
                    vec![String::from("not read: an erase under way, or none begun")],
                    vec![],
                );
            }
            None => {}
        }
    };
    let steps = s.steps();
    say(&format!(
        "wd2_flash {build}: the run ended at step {steps} ({}; {stop:?}) after {:.0} s of host time; its idle \
         screen by step {idle_at:?}; {} erase(s), {} word(s) programmed, {} suspend(s); {} entries lost, {} \
         fault(s) of the drive",
        secs(steps),
        t0.elapsed().as_secs_f64(),
        chip.erases,
        chip.programs,
        chip.suspends,
        gone.len(),
        found.len()
    ));
    c.ok(
        &format!("no stop: the run went its way to step {steps} ({stop:?})"),
        matches!(stop, RunStop::Budget),
    )?;
    c.eq(
        "entries lost",
        Vec::<String>::new(),
        gone.into_iter().take(12).collect(),
    )?;
    c.ok(
        &format!("the driver erased {} block(s), at least {ERASES}", chip.erases),
        chip.erases >= ERASES,
    )?;
    c.eq(
        "faults of the drive after its blocks were used again",
        Vec::<String>::new(),
        found.into_iter().take(12).collect(),
    )?;
    c.ok("S60's idle screen", idle_at.is_some())?;
    panel_took_all(c, &s)
}

fn main() {
    let phone = |(build, phone): (&'static str, &'static str)| {
        let name = format!(
            "wd2: the {phone} erases its drive's blocks and uses them again: started with the drive used up but for its \
             last blocks, it comes to its idle screen and its drive is whole"
        );
        trial::on_die(&name, build, false, move |c| uses_its_drive_again(c, build))
    };
    trial::run(PHONES.map(phone).into());
}
